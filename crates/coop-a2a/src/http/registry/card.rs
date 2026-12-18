//! Agent Card — Registry discovery surface.

use super::super::AppState;
use crate::registry_http::build_card;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::Json;

pub async fn agent_card(State(s): State<AppState>) -> impl IntoResponse {
    let mcp = s.mcp.read().expect("mcp").clone();
    Json(build_card(&s.public_url, s.hub.agents(), &s.auth, &mcp))
}
