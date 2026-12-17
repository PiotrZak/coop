//! Routing BC — AuthN → skill AuthZ → membership → dispatch.

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::models::{auth_failure, JsonRpcRequest, JsonRpcResponse};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use coop_domain::{AssuranceLevel, DenialReason, Fleet, IdentityProof, Principal};
use coop_identity::IdentityAuth;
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
        let primary = self.resolve_agent(target, skill)?;
        let target_id = primary.id().to_string();
        self.ensure_fleet_membership(&auth.principal, &target_id)?;

        tracing::info!(
            agent = %auth.principal.agent_id,
            skill,
            target_agent = %target_id,
            trust = %auth.trust.as_str(),
            proof = %auth.proof.as_str(),
            "hub message/send"
        );

        let mut resp = self
            .dispatch_with_fallback(primary, target.is_some(), skill, &req)
            .await?;
        attach_trust(&mut resp, auth, &target_id);
        Ok(resp)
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
        let (principal, trust, proof) = self
            .auth
            .authenticate_and_authorize(headers, scope)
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
        Ok(AuthContext {
            principal,
            trust,
            proof,
        })
    }

    /// Operator must share a fleet with the target.
    /// Scoped Service/Admin may reach targets only in fleets listed on `principal.fleet_ids`
    /// (no blanket role bypass — PLAN_AUTH_TRUST).
    /// Empty fleet list = open (local demos without roster; fail-closed is Auth Inc 3).
    fn ensure_fleet_membership(
        &self,
        principal: &Principal,
        target_id: &str,
    ) -> Result<(), HubError> {
        let fleets = self.fleets.read().expect("fleets");
        if fleets.is_empty() {
            return Ok(());
        }
        let scoped = fleets
            .iter()
            .any(|f| principal.has_fleet_scope(&f.id) && f.contains(target_id));
        if scoped {
            return Ok(());
        }
        let Some(caller) = principal.mapped_agent_id() else {
            return Err(HubError::Auth {
                status: StatusCode::FORBIDDEN,
                code: -32003,
                message: format!(
                    "403 Forbidden: principal has no agent mapping ({})",
                    DenialReason::IdentityMappingMissing
                ),
            });
        };
        let co_member = fleets
            .iter()
            .any(|f| f.contains(caller) && f.contains(target_id));
        if co_member {
            return Ok(());
        }
        Err(HubError::Auth {
            status: StatusCode::FORBIDDEN,
            code: -32003,
            message: format!(
                "403 Forbidden: `{caller}` and `{target_id}` are not co-members of any fleet ({})",
                DenialReason::NotFleetMember
            ),
        })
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
        primary: Arc<dyn AgentBackend>,
        explicit_target: bool,
        skill: &str,
        req: &JsonRpcRequest,
    ) -> Result<JsonRpcResponse, HubError> {
        match primary.dispatch_skill(skill, req).await {
            Ok(r) => Ok(r),
            Err(e) if !explicit_target => {
                if let Some(fb) = self.agents.fallback_for_skill(skill, primary.id()) {
                    tracing::warn!(
                        primary = %primary.id(),
                        fallback = %fb.id(),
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

fn attach_trust(resp: &mut JsonRpcResponse, auth: &AuthContext, target_agent: &str) {
    let Some(obj) = resp.result.as_mut().and_then(|r| r.as_object_mut()) else {
        return;
    };
    obj.insert(
        "coop_trust".into(),
        serde_json::json!({
            "band": auth.trust.as_str(),
            "assurance": auth.trust.as_str(),
            "proof": auth.proof.as_str(),
            "agent_id": auth.principal.agent_id,
            "tenant_id": auth.principal.tenant_id,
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
    use coop_domain::{FleetAgent, Role};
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
            agents: vec![
                FleetAgent::agent("agent-a", "tenant-a"),
                FleetAgent::system("agents-http"),
            ],
        }]);
        let p = Principal {
            agent_id: "agent-a".into(),
            tenant_id: "tenant-a".into(),
            roles: vec![Role::Operator],
            fleet_ids: vec![],
        };
        assert!(hub.ensure_fleet_membership(&p, "agents-http").is_ok());
        assert!(hub.ensure_fleet_membership(&p, "mas").is_err());
    }

    #[test]
    fn scoped_service_allows_target_in_granted_fleet() {
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: "temporal-worker".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Service],
            fleet_ids: vec!["procurement".into()],
        };
        assert!(hub.ensure_fleet_membership(&p, "agents-http").is_ok());
    }

    #[test]
    fn unbound_admin_with_fleet_scope_allowed() {
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: String::new(),
            tenant_id: "shared".into(),
            roles: vec![Role::Admin],
            fleet_ids: vec!["procurement".into()],
        };
        assert!(p.mapped_agent_id().is_none());
        assert!(hub.ensure_fleet_membership(&p, "agents-http").is_ok());
    }

    #[test]
    fn service_without_fleet_scope_denied() {
        let hub = test_hub(vec![Fleet {
            id: "procurement".into(),
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: "temporal-worker".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Service],
            fleet_ids: vec![],
        };
        assert!(hub.ensure_fleet_membership(&p, "agents-http").is_err());
    }

    #[test]
    fn service_scope_does_not_cover_other_fleet() {
        let hub = test_hub(vec![Fleet {
            id: "other".into(),
            agents: vec![FleetAgent::system("agents-http")],
        }]);
        let p = Principal {
            agent_id: "coop-gateway".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Service],
            fleet_ids: vec!["procurement".into()],
        };
        assert!(hub.ensure_fleet_membership(&p, "agents-http").is_err());
    }

    #[test]
    fn attaches_trust_when_result_object() {
        let mut resp = JsonRpcResponse::ok("1", json!({ "status": "ok" }));
        let auth = AuthContext {
            principal: Principal {
                agent_id: "agent-a".into(),
                tenant_id: "tenant-a".into(),
                roles: vec![Role::Operator],
                fleet_ids: vec![],
            },
            trust: AssuranceLevel::Low,
            proof: IdentityProof::SharedSecret,
        };
        attach_trust(&mut resp, &auth, "mcp");
        let trust = resp.result.as_ref().unwrap()["coop_trust"].clone();
        assert_eq!(trust["agent_id"], "agent-a");
        assert_eq!(trust["target_agent"], "mcp");
        assert_eq!(trust["band"], "low");
    }
}
