//! Identity HTTP — whoami introspection.

use super::AppState;
use crate::models::auth_failure;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;

pub async fn whoami(State(s): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let (principal, proof) = match s.auth.authenticate(&headers).await {
        Ok(p) => p,
        Err(e) => {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    let assurance = principal.assurance(proof);
    Json(serde_json::json!({
        "agent_id": principal.agent_id,
        "tenant_id": principal.tenant_id,
        "roles": principal.roles,
        "fleet_ids": principal.fleet_ids,
        "assurance": assurance.as_str(),
        // Deprecated alias for assurance (PLAN_AUTH_TRUST).
        "trust": assurance.as_str(),
        "proof": proof,
    }))
    .into_response()
}
