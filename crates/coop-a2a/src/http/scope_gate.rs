//! Shared HTTP scope gate — Identity AuthZ for presentation handlers (SRP).

use super::{json_error, AppState};
use crate::auth_audit::audit_decision;
use crate::models::auth_failure;
use axum::http::{HeaderMap, StatusCode};
use coop_domain::{AuthenticationEvidence, AuthorizationDecision, Principal, Scope};
use coop_identity::IdentityAuth;

/// Authenticate + authorize `scope`; always audit; `Err` = ready HTTP response.
pub async fn require_scope(
    s: &AppState,
    headers: &HeaderMap,
    scope: Scope,
    audit_event: &str,
) -> Result<(Principal, AuthenticationEvidence, AuthorizationDecision), axum::response::Response> {
    authorize_scope(&s.auth, headers, scope, audit_event).await
}

pub(crate) async fn authorize_scope(
    auth: &IdentityAuth,
    headers: &HeaderMap,
    scope: Scope,
    audit_event: &str,
) -> Result<(Principal, AuthenticationEvidence, AuthorizationDecision), axum::response::Response> {
    let (principal, evidence, decision) =
        auth.authorize_decision(headers, scope).await.map_err(|e| {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            json_error(status, msg)
        })?;
    audit_decision(audit_event, &decision);
    if !decision.allowed {
        return Err(json_error(
            StatusCode::FORBIDDEN,
            decision.reason.map(|r| r.as_str()).unwrap_or("denied"),
        ));
    }
    Ok((principal, evidence, decision))
}
