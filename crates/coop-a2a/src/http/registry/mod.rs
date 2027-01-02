//! Registry presentation — Agent Card, fleets, connect (Registry BC).

mod connect;
mod fleets;
mod graphs;

use super::AppState;
use crate::card::build_card;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::Json;

pub use connect::connect_agent;
pub use fleets::{
    create_fleet, delete_fleet_member, get_fleet, list_fleets, patch_fleet, put_fleet_member,
    CreateFleetBody, PatchFleetBody, UpsertMemberBody,
};
pub use graphs::{delete_graph, delete_overlay, get_graph, list_overlays, put_graph, put_overlay};

pub async fn agent_card(State(s): State<AppState>) -> impl IntoResponse {
    let mcp = s
        .mcp
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Json(build_card(
        &s.public_url,
        s.hub.agents(),
        &s.auth,
        &mcp,
        &s.hub.catalog_overlays(),
        |agent_id, skill| {
            s.hub
                .agents()
                .get(agent_id)
                .is_some_and(|agent| s.hub.should_run_overlay(agent.as_ref(), skill))
        },
    ))
}
