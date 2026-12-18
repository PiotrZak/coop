//! Shared HTTP scope gate — Identity AuthZ for presentation handlers (SRP).

use super::AppState;
use crate::auth_audit::audit_decision;
use crate::models::auth_failure;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use coop_domain::{AuthenticationEvidence, AuthorizationDecision, Principal, Scope};

/// Authenticate + authorize `scope`; always audit; `Err` = ready HTTP response.
pub async fn require_scope(
    s: &AppState,
    headers: &HeaderMap,
    scope: Scope,
    audit_event: &str,
) -> Result<(Principal, AuthenticationEvidence, AuthorizationDecision), axum::response::Response> {
    let (principal, evidence, decision) =
        s.auth
            .authorize_decision(headers, scope)
            .await
            .map_err(|e| {
                let msg = e.to_string();
                let (status, _) = auth_failure(&msg);
                (status, Json(serde_json::json!({ "error": msg }))).into_response()
            })?;
    audit_decision(audit_event, &decision);
    if !decision.allowed {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": decision.reason.map(|r| r.as_str()).unwrap_or("denied")
            })),
        )
            .into_response());
    }
    Ok((principal, evidence, decision))
}
