//! Gateway HTTP handlers split by BC: Identity · Registry · Routing · Results.

mod health;
pub mod identity;
mod registry;
mod results;
mod routing;

pub use health::{health, ready};
pub use identity::{
    create_principal, get_principal, mint_api_credential, patch_principal, revoke_api_credential,
    whoami, CreatePrincipalBody, MintApiKeyBody, PatchPrincipalBody,
};
pub use registry::{
    agent_card, connect_agent, create_fleet, delete_fleet_member, delete_graph, delete_overlay,
    get_fleet, get_graph, list_fleets, list_overlays, patch_fleet, put_fleet_member, put_graph,
    put_overlay, CreateFleetBody, PatchFleetBody, UpsertMemberBody,
};
pub use results::{get_result, get_run};
pub use routing::a2a_rpc;

use crate::card::McpBinding;
use crate::hub::HubService;
use crate::models::audit_decision;
use crate::temporal_fleet::TemporalConfig;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use coop_domain::{AuthenticationEvidence, AuthorizationDecision, Fleet, Principal, Scope};
use coop_identity::{IdentityAuth, IdentityError};
use coop_store::CoopStore;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct AppState {
    pub public_url: String,
    pub hub: HubService,
    pub auth: Arc<IdentityAuth>,
    pub mcp: Arc<RwLock<Vec<McpBinding>>>,
    pub store: Option<Arc<CoopStore>>,
    pub connect_lock: Arc<tokio::sync::Mutex<()>>,
    pub temporal: TemporalConfig,
}

impl AppState {
    pub fn with_fleets<R>(&self, f: impl FnOnce(&[Fleet]) -> R) -> R {
        let arc = self.hub.fleets();
        let guard = arc
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&guard)
    }

    pub fn clone_fleets(&self) -> Vec<Fleet> {
        self.with_fleets(<[Fleet]>::to_vec)
    }

    pub fn fleets_lock(&self) -> Arc<RwLock<Vec<Fleet>>> {
        self.hub.fleets()
    }
}

pub(crate) fn json_error(status: StatusCode, error: impl Into<String>) -> Response {
    (
        status,
        axum::Json(serde_json::json!({ "error": error.into() })),
    )
        .into_response()
}

pub(crate) fn require_store<'a>(
    s: &'a AppState,
    purpose: &str,
) -> Result<&'a Arc<CoopStore>, Response> {
    s.store.as_ref().ok_or_else(|| {
        json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("redis required for {purpose}"),
        )
    })
}

/// Authenticate + authorize `scope`; always audit; `Err` = ready HTTP response.
pub async fn require_scope(
    s: &AppState,
    headers: &HeaderMap,
    scope: Scope,
    audit_event: &str,
) -> Result<(Principal, AuthenticationEvidence, AuthorizationDecision), Response> {
    authorize_scope(&s.auth, headers, scope, audit_event).await
}

pub(crate) async fn authorize_scope(
    auth: &IdentityAuth,
    headers: &HeaderMap,
    scope: Scope,
    audit_event: &str,
) -> Result<(Principal, AuthenticationEvidence, AuthorizationDecision), Response> {
    let (principal, evidence, decision) =
        auth.authorize_decision(headers, scope).await.map_err(|e| {
            let status = match &e {
                IdentityError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
                IdentityError::Forbidden(_) => StatusCode::FORBIDDEN,
                IdentityError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            };
            json_error(status, e.to_string())
        })?;
    audit_decision(audit_event, &decision);
    if !decision.allowed {
        return Err(denied_response(scope, &decision));
    }
    Ok((principal, evidence, decision))
}

fn denied_response(scope: Scope, decision: &AuthorizationDecision) -> Response {
    let reason = decision.reason.map(|r| r.as_str()).unwrap_or("denied");
    if decision.reason == Some(coop_domain::DenialReason::AssuranceInsufficient) {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({
                "error": reason,
                "scope": scope.as_str(),
                "actual_assurance": decision.assurance.as_str(),
                "required_assurance": scope.min_assurance().as_str(),
                "hint": "Authenticate with OAuth2/OIDC (medium) or mTLS (high), or use an active Admin principal.",
            })),
        )
            .into_response();
    }
    json_error(StatusCode::FORBIDDEN, reason)
}
