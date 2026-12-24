//! Routing BC — AuthN → skill AuthZ → membership → dispatch → audit.

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::auth_audit::audit_decision;
use crate::models::{auth_failure, JsonRpcRequest, JsonRpcResponse};
use crate::observability::{observe_root, SpanAttrs};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use coop_domain::{
    AssuranceLevel, AuthorizationDecision, DenialReason, Fleet, IdentityProof, Principal,
};
use coop_identity::IdentityAuth;
use serde_json::json;
use std::sync::{Arc, RwLock};

/// Authenticated + skill-authorized caller (built once per `message/send`).
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub principal: Principal,
    /// Assurance band (proof only). Wire alias remains `trust` / `coop_trust.band`.
    pub trust: AssuranceLevel,
    pub proof: IdentityProof,
}

#[derive(Clone)]
pub struct HubService {
    auth: Arc<IdentityAuth>,
    agents: AgentRegistry,
    fleets: Arc<RwLock<Vec<Fleet>>>,
    /// When set, AuthZ refreshes roster from Registry (fail closed on error).
    store: Option<Arc<coop_store::CoopStore>>,
}

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error("{message}")]
    Auth {
        status: StatusCode,
        code: i32,
        message: String,
    },
    #[error("{message}")]
    BadRequest { code: i32, message: String },
    #[error("upstream error: {0}")]
    Upstream(#[source] anyhow::Error),
}

impl HubError {
    pub fn rpc_code(&self) -> i32 {
        match self {
            Self::Auth { code, .. } | Self::BadRequest { code, .. } => *code,
            Self::Upstream(_) => -32002,
        }
    }

    pub fn http_status(&self) -> StatusCode {
        match self {
            Self::Auth { status, .. } => *status,
            Self::BadRequest { .. } => StatusCode::BAD_REQUEST,
            Self::Upstream(_) => StatusCode::BAD_GATEWAY,
        }
    }

    /// JSON-RPC error envelope (A2A needs the request `id`).
    pub fn into_rpc_response(self, id: impl Into<String>) -> Response {
        (
            self.http_status(),
            Json(JsonRpcResponse::err(id, self.rpc_code(), self.to_string())),
        )
            .into_response()
    }
}

impl IntoResponse for HubError {
    fn into_response(self) -> Response {
        self.into_rpc_response(String::new())
    }
}

/// `COOP_DEV_OPEN_FLEETS=1` — allow A2A when no fleets are loaded (local only).
pub fn dev_open_fleets() -> bool {
    matches!(
        std::env::var("COOP_DEV_OPEN_FLEETS")
            .ok()
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes"
    )
}

fn require_redis() -> bool {
    matches!(
        std::env::var("COOP_REQUIRE_REDIS")
            .ok()
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes"
    )
}

impl HubService {
    pub fn new(
        auth: Arc<IdentityAuth>,
        agents: AgentRegistry,
        fleets: Arc<RwLock<Vec<Fleet>>>,
    ) -> Self {
        Self {
            auth,
            agents,
            fleets,
            store: None,
        }
    }

    pub fn with_store(mut self, store: Arc<coop_store::CoopStore>) -> Self {
        self.store = Some(store);
        self
    }

    pub fn store(&self) -> Option<&Arc<coop_store::CoopStore>> {
        self.store.as_ref()
    }

    /// Refresh in-memory fleets from Registry when a store is configured.
    pub async fn sync_fleets(&self) -> Result<(), HubError> {
        match &self.store {
            Some(store) => match store.fleets().list_fleets().await {
                Ok(fleets) => {
                    *self.fleets.write().expect("fleets") = fleets;
                    Ok(())
                }
                Err(e) => Err(HubError::Auth {
                    status: StatusCode::SERVICE_UNAVAILABLE,
                    code: -32004,
                    message: format!("503 Service Unavailable: stale_authorization_state ({e})"),
                }),
            },
            None if require_redis() => Err(HubError::Auth {
                status: StatusCode::SERVICE_UNAVAILABLE,
                code: -32004,
                message: "503 Service Unavailable: redis required for fleet AuthZ".into(),
            }),
            None => Ok(()),
        }
    }

    pub fn agents(&self) -> &AgentRegistry {
        &self.agents
    }

    pub fn fleets(&self) -> Arc<RwLock<Vec<Fleet>>> {
        self.fleets.clone()
    }

    pub async fn handle_message_send(
        &self,
        headers: &HeaderMap,
        req: JsonRpcRequest,
    ) -> Result<JsonRpcResponse, HubError> {
        let (skill, target) = {
            let (s, t) = req_skill_target(&req);
            (s.to_string(), t.map(str::to_string))
        };
        let auth = self.authorize(headers, &skill).await?;
        self.dispatch_authorized(&auth, &skill, target.as_deref(), req)
            .await
    }

    /// Same as [`Self::handle_message_send`] when AuthContext was built by the caller/extractor.
    pub async fn dispatch_authorized(
        &self,
        auth: &AuthContext,
        skill: &str,
        target: Option<&str>,
        req: JsonRpcRequest,
    ) -> Result<JsonRpcResponse, HubError> {
        self.sync_fleets().await?;
        let primary = self.resolve_agent(target, skill)?;
        let target_id = primary.id().to_string();
        let _authz_req = auth.principal.authorization_request(
            "a2a.message_send",
            None,
            None,
            Some(target_id.clone()),
        );
        let fleet_decision =
            self.ensure_fleet_membership(&auth.principal, &target_id, auth.trust)?;
        audit_decision("a2a.fleet", &fleet_decision);
        check_tenant_alignment(auth, &req)?;

        tracing::info!(
            agent = %auth.principal.agent_id,
            skill,
            target_agent = %target_id,
            trust = %auth.trust.as_str(),
            proof = %auth.proof.as_str(),
            "hub message/send"
        );

        let backend_kind = format!("{:?}", primary.config().kind);
        let attrs = SpanAttrs {
            metadata: json!({
                "trust.band": auth.trust.as_str(),
                "skill": skill,
                "backend.kind": backend_kind,
                "agent_id": auth.principal.agent_id,
                "tenant_id": auth.principal.tenant_id,
                "target_agent": target_id,
                "proof": auth.proof.as_str(),
            }),
            input: Some(json!({
                "skill": skill,
                "target_agent": &target_id,
                "params": &req.params,
            })),
            tags: vec!["coop".into(), "a2a".into()],
            user_id: Some(auth.principal.agent_id.clone()),
            session_id: message_data_tenant(&req),
            ..Default::default()
        };
        let explicit = target.is_some();
        let result = observe_root("a2a.message_send", attrs, |sink| async move {
            match self
                .dispatch_with_fallback(auth, primary, explicit, skill, &req)
                .await
            {
                Ok(mut resp) => {
                    attach_trust(&mut resp, auth, &target_id, &req);
                    self.persist_result(auth, skill, &target_id, &fleet_decision, &resp);
                    if let Some(err) = &resp.error {
                        sink.set_error(err.message.clone());
                        sink.set_output(json!({
                            "error": { "code": err.code, "message": err.message },
                            "target_agent": target_id,
                        }));
                    } else {
                        sink.set_output(json!({
                            "target_agent": target_id,
                            "result": resp.result.clone().unwrap_or(json!(null)),
                        }));
                    }
                    Ok(resp)
                }
                Err(e) => {
                    sink.set_error(e.to_string());
                    Err(e)
                }
            }
        })
        .await?;
        Ok(result)
    }

    /// Best-effort hop persistence (`coop:result:*`). Soft-fail unless Redis is required.
    fn persist_result(
        &self,
        auth: &AuthContext,
        skill: &str,
        target_id: &str,
        fleet_decision: &AuthorizationDecision,
        resp: &JsonRpcResponse,
    ) {
        let Some(store) = &self.store else {
            return;
        };
        let status = if resp.error.is_some() {
            "error"
        } else if let Some(state) = resp
            .result
            .as_ref()
            .and_then(|r| r.pointer("/artifact/data/state"))
            .and_then(|v| v.as_str())
            .and_then(coop_recipes::RunState::parse)
        {
            state.persist_status()
        } else if resp
            .result
            .as_ref()
            .and_then(|r| r.pointer("/artifact/data/ok"))
            .and_then(|v| v.as_bool())
            == Some(false)
        {
            "error"
        } else if resp
            .result
            .as_ref()
            .and_then(|r| r.pointer("/artifact/data/partial"))
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            "partial"
        } else {
            "ok"
        };
        let artifact_json = if let Some(err) = &resp.error {
            serde_json::json!({"code": err.code, "message": err.message}).to_string()
        } else {
            resp.result
                .as_ref()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "{}".into())
        };
        let created_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let hops_json = coop_recipes::hops_summary_json(&artifact_json);
        let stored = coop_store::StoredResult {
            task_id: resp.id.clone(),
            fleet_id: fleet_decision.fleet_id.clone(),
            skill: Some(skill.to_string()),
            target_agent: Some(target_id.to_string()),
            principal_id: Some(auth.principal.agent_id.clone()),
            agent_id: auth.principal.mapped_agent_id().map(str::to_string),
            status: status.into(),
            assurance: Some(auth.trust.as_str().to_string()),
            identity_revision: Some(auth.principal.identity_revision),
            fleet_revision: fleet_decision.fleet_revision,
            artifact_json,
            hops_json,
            created_at,
        };
        let store = store.clone();
        tokio::spawn(async move {
            if let Err(e) = store.results().put(&stored).await {
                if require_redis() {
                    tracing::error!(error = %e, "result persist failed (redis required)");
                } else {
                    tracing::debug!(error = %e, "result persist skipped");
                }
            }
        });
    }

    pub async fn authorize(
        &self,
        headers: &HeaderMap,
        skill: &str,
    ) -> Result<AuthContext, HubError> {
        let scope = coop_registry::for_skill(skill).map_err(|e| HubError::BadRequest {
            code: -32602,
            message: e.to_string(),
        })?;
        let (principal, evidence, decision) = self
            .auth
            .authorize_decision(headers, scope)
            .await
            .map_err(|e| {
                let msg = e.to_string();
                let (status, code) = auth_failure(&msg);
                HubError::Auth {
                    status,
                    code,
                    message: format!("{status}: {msg}"),
                }
            })?;
        audit_decision("a2a.scope", &decision);
        if !decision.allowed {
            let reason = decision.reason.map(|r| r.as_str()).unwrap_or("denied");
            return Err(HubError::Auth {
                status: StatusCode::FORBIDDEN,
                code: -32003,
                message: format!("403 Forbidden: {reason}"),
            });
        }
        Ok(AuthContext {
            principal,
            trust: evidence.assurance,
            proof: evidence.method,
        })
    }

    /// Check caller may reach `target_id` under current fleet roster (Inc 3 fail-closed).
    pub async fn check_fleet_access(
        &self,
        principal: &Principal,
        target_id: &str,
        assurance: AssuranceLevel,
    ) -> Result<AuthorizationDecision, HubError> {
        self.sync_fleets().await?;
        self.ensure_fleet_membership(principal, target_id, assurance)
    }

    /// Membership for a named fleet (runs / process ops).
    pub async fn check_fleet_member(
        &self,
        principal: &Principal,
        fleet_id: &str,
        assurance: AssuranceLevel,
    ) -> Result<AuthorizationDecision, HubError> {
        self.sync_fleets().await?;
        self.check_fleet_member_locked(principal, fleet_id, assurance)
    }

    fn check_fleet_member_locked(
        &self,
        principal: &Principal,
        fleet_id: &str,
        assurance: AssuranceLevel,
    ) -> Result<AuthorizationDecision, HubError> {
        let fleets = self.fleets.read().expect("fleets");
        if fleets.is_empty() {
            if dev_open_fleets() {
                return Ok(AuthorizationDecision::allow(
                    principal.agent_id.clone(),
                    principal.mapped_agent_id().map(str::to_string),
                    assurance,
                    vec!["fleet:membership".into()],
                )
                .with_identity_revision(principal.identity_revision));
            }
            let d = AuthorizationDecision::deny(
                principal.agent_id.clone(),
                principal.mapped_agent_id().map(str::to_string),
                assurance,
                DenialReason::FleetNotFound,
                vec!["fleet:membership".into()],
            )
            .with_identity_revision(principal.identity_revision);
            return Err(membership_err(&d));
        }
        let Some(fleet) = fleets.iter().find(|f| f.id == fleet_id) else {
            let d = AuthorizationDecision {
                allowed: false,
                reason: Some(DenialReason::FleetNotFound),
                principal_id: principal.agent_id.clone(),
                agent_id: principal.mapped_agent_id().map(str::to_string),
                fleet_id: Some(fleet_id.into()),
                fleet_revision: None,
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            };
            return Err(membership_err(&d));
        };
        if !fleet.is_active() {
            let d = AuthorizationDecision {
                allowed: false,
                reason: Some(DenialReason::FleetSuspended),
                principal_id: principal.agent_id.clone(),
                agent_id: principal.mapped_agent_id().map(str::to_string),
                fleet_id: Some(fleet.id.clone()),
                fleet_revision: Some(fleet.revision),
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            };
            return Err(membership_err(&d));
        }
        // Scoped Service/Admin may seed an empty fleet (POST /fleets → connect).
        if principal.has_fleet_scope(&fleet.id) {
            return Ok(AuthorizationDecision {
                allowed: true,
                reason: None,
                principal_id: principal.agent_id.clone(),
                agent_id: principal.mapped_agent_id().map(str::to_string),
                fleet_id: Some(fleet.id.clone()),
                fleet_revision: Some(fleet.revision),
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            });
        }
        if fleet.is_empty_roster() {
            let d = AuthorizationDecision {
                allowed: false,
                reason: Some(DenialReason::NotFleetMember),
                principal_id: principal.agent_id.clone(),
                agent_id: principal.mapped_agent_id().map(str::to_string),
                fleet_id: Some(fleet.id.clone()),
                fleet_revision: Some(fleet.revision),
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            };
            return Err(membership_err(&d));
        }
        let Some(caller) = principal.mapped_agent_id() else {
            let d = AuthorizationDecision {
                allowed: false,
                reason: Some(DenialReason::IdentityMappingMissing),
                principal_id: principal.agent_id.clone(),
                agent_id: None,
                fleet_id: Some(fleet.id.clone()),
                fleet_revision: Some(fleet.revision),
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            };
            return Err(membership_err(&d));
        };
        if fleet.contains_active(caller) {
            return Ok(AuthorizationDecision {
                allowed: true,
                reason: None,
                principal_id: principal.agent_id.clone(),
                agent_id: Some(caller.into()),
                fleet_id: Some(fleet.id.clone()),
                fleet_revision: Some(fleet.revision),
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            });
        }
        let d = AuthorizationDecision {
            allowed: false,
            reason: Some(DenialReason::NotFleetMember),
            principal_id: principal.agent_id.clone(),
            agent_id: Some(caller.into()),
            fleet_id: Some(fleet.id.clone()),
            fleet_revision: Some(fleet.revision),
            identity_revision: Some(principal.identity_revision),
            assurance,
            permissions_checked: vec!["fleet:membership".into()],
        };
        Err(membership_err(&d))
    }

    /// Operator must share a fleet with the target.
    /// Scoped Service/Admin may reach targets only in fleets listed on `principal.fleet_ids`.
    /// Fail closed: empty roster / missing fleets deny unless `COOP_DEV_OPEN_FLEETS=1`.
    fn ensure_fleet_membership(
        &self,
        principal: &Principal,
        target_id: &str,
        assurance: AssuranceLevel,
    ) -> Result<AuthorizationDecision, HubError> {
        let fleets = self.fleets.read().expect("fleets");
        if fleets.is_empty() {
            if dev_open_fleets() {
                return Ok(AuthorizationDecision::allow(
                    principal.agent_id.clone(),
                    principal.mapped_agent_id().map(str::to_string),
                    assurance,
                    vec!["fleet:membership".into()],
                )
                .with_identity_revision(principal.identity_revision));
            }
            let d = AuthorizationDecision::deny(
                principal.agent_id.clone(),
                principal.mapped_agent_id().map(str::to_string),
                assurance,
                DenialReason::FleetNotFound,
                vec!["fleet:membership".into()],
            )
            .with_identity_revision(principal.identity_revision);
            return Err(membership_err(&d));
        }

        let scoped = fleets.iter().find(|f| {
            f.is_active()
                && !f.is_empty_roster()
                && principal.has_fleet_scope(&f.id)
                && f.contains_active(target_id)
        });
        if let Some(fleet) = scoped {
            return Ok(AuthorizationDecision {
                allowed: true,
                reason: None,
                principal_id: principal.agent_id.clone(),
                agent_id: principal.mapped_agent_id().map(str::to_string),
                fleet_id: Some(fleet.id.clone()),
                fleet_revision: Some(fleet.revision),
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            });
        }

        let Some(caller) = principal.mapped_agent_id() else {
            let d = AuthorizationDecision::deny(
                principal.agent_id.clone(),
                None,
                assurance,
                DenialReason::IdentityMappingMissing,
                vec!["fleet:membership".into()],
            )
            .with_identity_revision(principal.identity_revision);
            return Err(membership_err(&d));
        };

        let shared = fleets.iter().find(|f| {
            f.is_active()
                && !f.is_empty_roster()
                && f.contains_active(caller)
                && f.contains_active(target_id)
        });
        if let Some(fleet) = shared {
            return Ok(AuthorizationDecision {
                allowed: true,
                reason: None,
                principal_id: principal.agent_id.clone(),
                agent_id: Some(caller.into()),
                fleet_id: Some(fleet.id.clone()),
                fleet_revision: Some(fleet.revision),
                identity_revision: Some(principal.identity_revision),
                assurance,
                permissions_checked: vec!["fleet:membership".into()],
            });
        }

        // Suspended member edge
        if fleets.iter().any(|f| {
            f.is_active()
                && (f.get(caller).is_some_and(|m| !m.is_active())
                    || f.get(target_id).is_some_and(|m| !m.is_active()))
        }) {
            let d = AuthorizationDecision::deny(
                principal.agent_id.clone(),
                Some(caller.into()),
                assurance,
                DenialReason::NotFleetMember,
                vec!["fleet:membership".into()],
            )
            .with_identity_revision(principal.identity_revision);
            return Err(membership_err(&d));
        }
        if fleets
            .iter()
            .any(|f| f.contains(target_id) && !f.is_active())
        {
            let d = AuthorizationDecision::deny(
                principal.agent_id.clone(),
                Some(caller.into()),
                assurance,
                DenialReason::FleetSuspended,
                vec!["fleet:membership".into()],
            )
            .with_identity_revision(principal.identity_revision);
            return Err(membership_err(&d));
        }
        let d = AuthorizationDecision::deny(
            principal.agent_id.clone(),
            Some(caller.into()),
            assurance,
            DenialReason::NotFleetMember,
            vec!["fleet:membership".into()],
        )
        .with_identity_revision(principal.identity_revision);
        Err(membership_err(&d))
    }

    fn resolve_agent(
        &self,
        target: Option<&str>,
        skill: &str,
    ) -> Result<Arc<dyn AgentBackend>, HubError> {
        self.agents
            .resolve(target, skill)
            .map_err(|message| HubError::BadRequest {
                code: -32602,
                message,
            })
    }

    async fn dispatch_with_fallback(
        &self,
        auth: &AuthContext,
        primary: Arc<dyn AgentBackend>,
        explicit_target: bool,
        skill: &str,
        req: &JsonRpcRequest,
    ) -> Result<JsonRpcResponse, HubError> {
        match primary.dispatch_skill(skill, req).await {
            Ok(r) => Ok(r),
            Err(e) if !explicit_target => {
                if let Some(fb) = self.agents.fallback_for_skill(skill, primary.id()) {
                    let fb_id = fb.id().to_string();
                    let fleet_decision =
                        self.ensure_fleet_membership(&auth.principal, &fb_id, auth.trust)?;
                    audit_decision("a2a.fleet.fallback", &fleet_decision);
                    tracing::warn!(
                        primary = %primary.id(),
                        fallback = %fb_id,
                        error = %e,
                        "fallback"
                    );
                    fb.dispatch_skill(skill, req).await.map_err(upstream_err)
                } else {
                    Err(upstream_err(e))
                }
            }
            Err(e) => Err(upstream_err(e)),
        }
    }
}

fn membership_err(d: &AuthorizationDecision) -> HubError {
    audit_decision("fleet.membership", d);
    let reason = d.reason.map(|r| r.as_str()).unwrap_or("denied");
    HubError::Auth {
        status: StatusCode::FORBIDDEN,
        code: -32003,
        message: format!("403 Forbidden: {reason}"),
    }
}

pub fn req_skill_target(req: &JsonRpcRequest) -> (&str, Option<&str>) {
    let skill = req
        .params
        .get("skill")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let target = req.params.get("target_agent").and_then(|v| v.as_str());
    (skill, target)
}

fn message_data_tenant(req: &JsonRpcRequest) -> Option<String> {
    let data = crate::models::message_from_params(&req.params).data_value()?;
    coop_recipes::tenant_from_data(&data)
        .or_else(|| data.get("data").and_then(coop_recipes::tenant_from_data))
}

/// When principal is bound to a real tenant (not `shared`/empty), message `tenant_id` must match.
fn check_tenant_alignment(auth: &AuthContext, req: &JsonRpcRequest) -> Result<(), HubError> {
    let principal_tenant = auth.principal.tenant_id.trim();
    if principal_tenant.is_empty() || principal_tenant.eq_ignore_ascii_case("shared") {
        return Ok(());
    }
    let Some(msg_tenant) = message_data_tenant(req) else {
        return Ok(());
    };
    if msg_tenant != principal_tenant {
        return Err(HubError::Auth {
            status: StatusCode::FORBIDDEN,
            code: -32003,
            message: format!(
                "tenant mismatch: principal tenant_id=`{principal_tenant}` vs args tenantId=`{msg_tenant}`"
            ),
        });
    }
    Ok(())
}

fn attach_trust(
    resp: &mut JsonRpcResponse,
    auth: &AuthContext,
    target_agent: &str,
    req: &JsonRpcRequest,
) {
    let Some(obj) = resp.result.as_mut().and_then(|r| r.as_object_mut()) else {
        return;
    };
    let data_tenant = message_data_tenant(req);
    let principal_tenant = auth.principal.tenant_id.trim();
    let tenant_id =
        if principal_tenant.is_empty() || principal_tenant.eq_ignore_ascii_case("shared") {
            data_tenant
                .clone()
                .unwrap_or_else(|| auth.principal.tenant_id.clone())
        } else {
            auth.principal.tenant_id.clone()
        };
    obj.insert(
        "coop_trust".into(),
        serde_json::json!({
            "band": auth.trust.as_str(),
            "assurance": auth.trust.as_str(),
            "proof": auth.proof.as_str(),
            "agent_id": auth.principal.agent_id,
            "tenant_id": tenant_id,
            "principal_tenant_id": auth.principal.tenant_id,
            "data_tenant_id": data_tenant,
            "target_agent": target_agent,
        }),
    );
}

fn upstream_err(e: impl Into<anyhow::Error>) -> HubError {
    HubError::Upstream(e.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use coop_domain::{FleetAgent, FleetStatus, Role};
    use serde_json::json;

    #[test]
    fn parses_skill_and_target() {
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "vendor-risk-analysis",
                "target_agent": "mcp",
            }),
        };
        assert_eq!(
            req_skill_target(&req),
            ("vendor-risk-analysis", Some("mcp"))
        );
    }

    fn test_hub(fleets: Vec<Fleet>) -> HubService {
        use coop_identity::ApiKeyDirectory;
        HubService::new(
            Arc::new(IdentityAuth::new(ApiKeyDirectory::demo(), None, None)),
            AgentRegistry::default(),
            Arc::new(RwLock::new(fleets)),
        )
    }

    #[test]
    fn membership_allows_co_members() {
        let hub = test_hub(vec![Fleet {
            id: "ProcureIQ".into(),
            name: None,
            status: FleetStatus::Active,
            revision: 1,
            agents: vec![
                FleetAgent::system("operator"),
                FleetAgent::system("agents-http"),
            ],
        }]);
        let p = Principal {
            agent_id: "operator".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Operator],
            fleet_ids: vec![],
            status: Default::default(),
            identity_revision: 0,
        };
        assert!(hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .is_ok());
        assert!(hub
            .ensure_fleet_membership(&p, "mas", AssuranceLevel::Low)
            .is_err());
    }

    #[test]
    fn scoped_service_allows_target_in_granted_fleet() {
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            name: None,
            status: FleetStatus::Active,
            revision: 2,
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: "temporal-worker".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Service],
            fleet_ids: vec!["procurement".into()],
            status: Default::default(),
            identity_revision: 0,
        };
        let d = hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .unwrap();
        assert_eq!(d.fleet_revision, Some(2));
    }

    #[test]
    fn unbound_admin_with_fleet_scope_allowed() {
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            name: None,
            status: FleetStatus::Active,
            revision: 1,
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: String::new(),
            tenant_id: "shared".into(),
            roles: vec![Role::Admin],
            fleet_ids: vec!["procurement".into()],
            status: Default::default(),
            identity_revision: 0,
        };
        assert!(p.mapped_agent_id().is_none());
        assert!(hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .is_ok());
    }

    #[test]
    fn service_without_fleet_scope_denied() {
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            name: None,
            status: FleetStatus::Active,
            revision: 1,
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: "temporal-worker".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Service],
            fleet_ids: vec![],
            status: Default::default(),
            identity_revision: 0,
        };
        assert!(hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .is_err());
    }

    #[test]
    fn service_scope_does_not_cover_other_fleet() {
        let hub = test_hub(vec![Fleet {
            id: "other".into(),
            name: None,
            status: FleetStatus::Active,
            revision: 1,
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: "coop-gateway".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Service],
            fleet_ids: vec!["procurement".into()],
            status: Default::default(),
            identity_revision: 0,
        };
        assert!(hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .is_err());
    }

    #[test]
    fn empty_fleets_fail_closed() {
        let hub = test_hub(vec![]);
        let p = Principal {
            agent_id: "operator".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Operator],
            fleet_ids: vec![],
            status: Default::default(),
            identity_revision: 0,
        };
        assert!(hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .is_err());
    }

    #[test]
    fn suspended_member_denied() {
        use coop_domain::MemberStatus;
        let mut agents = vec![
            FleetAgent::system("operator"),
            FleetAgent::system("agents-http"),
        ];
        agents[0].status = MemberStatus::Suspended;
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            name: None,
            status: FleetStatus::Active,
            revision: 1,
            agents,
        }]);
        let p = Principal {
            agent_id: "operator".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Operator],
            fleet_ids: vec![],
            status: Default::default(),
            identity_revision: 0,
        };
        assert!(hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .is_err());
    }

    #[test]
    fn suspended_fleet_denied() {
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            name: None,
            status: FleetStatus::Suspended,
            revision: 3,
            agents: vec![
                FleetAgent::system("operator"),
                FleetAgent::system("agents-http"),
            ],
        }]);
        let p = Principal {
            agent_id: "operator".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Operator],
            fleet_ids: vec![],
            status: Default::default(),
            identity_revision: 0,
        };
        let err = hub
            .ensure_fleet_membership(&p, "agents-http", AssuranceLevel::Low)
            .unwrap_err()
            .to_string();
        assert!(err.contains("fleet_suspended") || err.contains("not_fleet_member"));
    }

    #[test]
    fn attaches_trust_when_result_object() {
        let mut resp = JsonRpcResponse::ok("1", json!({ "status": "ok" }));
        let auth = AuthContext {
            principal: Principal {
                agent_id: "operator".into(),
                tenant_id: "shared".into(),
                roles: vec![Role::Operator],
                fleet_ids: vec![],
                status: Default::default(),
                identity_revision: 0,
            },
            trust: AssuranceLevel::Low,
            proof: IdentityProof::SharedSecret,
        };
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: serde_json::json!({
                "skill": "x",
                "message": {"role":"user","parts":[{"kind":"data","data":{"tenant_id":"synthapse"}}]}
            }),
        };
        attach_trust(&mut resp, &auth, "mcp", &req);
        let trust = resp.result.as_ref().unwrap()["coop_trust"].clone();
        assert_eq!(trust["agent_id"], "operator");
        assert_eq!(trust["target_agent"], "mcp");
        assert_eq!(trust["band"], "low");
        assert_eq!(trust["tenant_id"], "synthapse");
        assert_eq!(trust["data_tenant_id"], "synthapse");
    }
}
