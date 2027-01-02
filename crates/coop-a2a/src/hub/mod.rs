//! Routing BC — AuthN -> skill AuthZ -> membership -> dispatch -> audit.

mod membership;
mod overlay;
mod results;

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::models::{audit_decision, JsonRpcRequest, JsonRpcResponse};
use crate::observability::{observe_root, SpanAttrs};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use coop_domain::{AssuranceLevel, AuthorizationDecision, Fleet, IdentityProof, Principal};
use coop_identity::{IdentityAuth, IdentityError};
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
    graphs: Arc<RwLock<coop_graph::CompiledCatalog>>,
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
    crate::env_flag("COOP_DEV_OPEN_FLEETS")
}

pub(crate) fn require_redis() -> bool {
    crate::env_flag("COOP_REQUIRE_REDIS")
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
            graphs: Arc::new(RwLock::new(coop_graph::CompiledCatalog::new())),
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
            Some(store) => match store.list_fleets().await {
                Ok(fleets) => {
                    *self
                        .fleets
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = fleets;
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
        let primary = self.resolve_effective(target, skill)?;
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
        membership::check_tenant_alignment(auth, &req)?;

        tracing::info!(
            agent = %auth.principal.agent_id,
            skill,
            target_agent = %target_id,
            trust = %auth.trust.as_str(),
            proof = %auth.proof.as_str(),
            "hub message/send"
        );

        let backend_kind = format!("{:?}", primary.config().kind);
        let backend_kind_for_store = backend_kind.clone();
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
            session_id: results::message_data_tenant(&req),
            ..Default::default()
        };
        let explicit = target.is_some();
        let result = observe_root("a2a.message_send", attrs, |sink| async move {
            match self
                .dispatch_hop(auth, primary, explicit, skill, &req)
                .await
            {
                Ok(mut resp) => {
                    results::attach_trust(&mut resp, auth, &target_id, &req);
                    results::persist_result(
                        self.store.as_ref(),
                        results::PersistMeta {
                            auth,
                            skill,
                            target_id: &target_id,
                            backend_kind: &backend_kind_for_store,
                            fleet_decision: &fleet_decision,
                        },
                        &req,
                        &resp,
                    );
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
                let (status, code) = match &e {
                    IdentityError::Unauthenticated(_) => (StatusCode::UNAUTHORIZED, -32001),
                    IdentityError::Forbidden(_) => (StatusCode::FORBIDDEN, -32003),
                    IdentityError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, -32004),
                };
                HubError::Auth {
                    status,
                    code,
                    message: format!("{status}: {e}"),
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
        let fleets = self
            .fleets
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        membership::authorize_fleet_member(&fleets, principal, fleet_id, assurance)
    }

    fn ensure_fleet_membership(
        &self,
        principal: &Principal,
        target_id: &str,
        assurance: AssuranceLevel,
    ) -> Result<AuthorizationDecision, HubError> {
        let fleets = self
            .fleets
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        membership::authorize_fleet_target(&fleets, principal, target_id, assurance)
    }

    async fn dispatch_hop(
        &self,
        auth: &AuthContext,
        primary: Arc<dyn AgentBackend>,
        explicit_target: bool,
        skill: &str,
        req: &JsonRpcRequest,
    ) -> Result<JsonRpcResponse, HubError> {
        if self.should_run_overlay(primary.as_ref(), skill) {
            let stack = std::sync::Mutex::new(Vec::new());
            return self
                .run_overlay(auth, primary.as_ref(), skill, req, &stack)
                .await;
        }
        self.dispatch_with_fallback(auth, primary, explicit_target, skill, req)
            .await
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

pub fn req_skill_target(req: &JsonRpcRequest) -> (&str, Option<&str>) {
    let skill = req
        .params
        .get("skill")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let target = req.params.get("target_agent").and_then(|v| v.as_str());
    (skill, target)
}
fn upstream_err(e: impl Into<anyhow::Error>) -> HubError {
    HubError::Upstream(e.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use coop_domain::{FleetAgent, FleetStatus, MemberStatus, Role};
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
            Arc::new(IdentityAuth::new(ApiKeyDirectory::new(), None, None)),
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
        results::attach_trust(&mut resp, &auth, "mcp", &req);
        let trust = resp.result.as_ref().unwrap()["coop_trust"].clone();
        assert_eq!(trust["agent_id"], "operator");
        assert_eq!(trust["target_agent"], "mcp");
        assert_eq!(trust["band"], "low");
        assert_eq!(trust["tenant_id"], "synthapse");
        assert_eq!(trust["data_tenant_id"], "synthapse");
    }
}
