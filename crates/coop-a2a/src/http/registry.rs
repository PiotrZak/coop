//! Registry HTTP — Agent Card, fleets, connect.

use super::AppState;
use crate::connect::{self, ConnectRequest};
use crate::models::auth_failure;
use crate::registry_http::build_card;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use coop_domain::{Fleet, Scope};

pub async fn agent_card(State(s): State<AppState>) -> impl IntoResponse {
    let mcp = s.mcp.read().expect("mcp").clone();
    Json(build_card(&s.public_url, s.hub.agents(), &s.auth, &mcp))
}

pub async fn list_fleets(State(s): State<AppState>) -> impl IntoResponse {
    if let Some(store) = &s.store {
        match store.fleets().list_fleets().await {
            Ok(fleets) => return Json(serde_json::json!({ "fleets": fleets })),
            Err(e) => tracing::warn!(error = %e, "Redis fleet list failed; using memory"),
        }
    }
    Json(serde_json::json!({ "fleets": s.fleets.read().expect("fleets").clone() }))
}

pub async fn get_fleet(
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    if let Some(store) = &s.store {
        match store.fleets().get_fleet(&id).await {
            Ok(Some(f)) => return Json(serde_json::json!(f)).into_response(),
            Ok(None) => {}
            Err(e) => tracing::warn!(error = %e, "Redis get fleet failed; using memory"),
        }
    }
    match s.fleets.read().expect("fleets").iter().find(|f| f.id == id) {
        Some(f) => Json(serde_json::json!(f)).into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": format!("unknown fleet `{id}`") })),
        )
            .into_response(),
    }
}

pub async fn connect_agent(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectRequest>,
) -> impl IntoResponse {
    // Identity BC: agent:register requires TrustScore ≥ High (Admin/Service key, or OIDC/mTLS).
    let (principal, trust, proof) = match s
        .auth
        .authenticate_and_authorize(&headers, Scope::AgentRegister)
        .await
    {
        Ok(p) => p,
        Err(e) => {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };

    match connect::prepare(body).await {
        Ok(prepared) => {
            let _guard = s.connect_lock.lock().await;
            if let Some(store) = &s.store {
                let result = async {
                    store
                        .agents()
                        .put_agent(prepared.backend.config(), true)
                        .await?;
                    store
                        .agents()
                        .put_mcp_scope(
                            prepared.backend.id(),
                            prepared.fleet_id.as_deref(),
                            prepared.for_agent.as_deref(),
                        )
                        .await?;
                    if let Some(fleet_id) = &prepared.fleet_id {
                        let mut fleets = store.fleets().list_fleets().await?;
                        Fleet::ensure_system_in(&mut fleets, fleet_id, prepared.backend.id());
                        if let Some(fleet) = fleets.iter().find(|f| &f.id == fleet_id) {
                            store.fleets().put_fleet(fleet).await?;
                        }
                    }
                    anyhow::Ok(())
                }
                .await;
                if let Err(e) = result {
                    tracing::error!(error = %e, "failed to persist connected agent");
                    return (
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        Json(serde_json::json!({ "error": "failed to persist connected agent" })),
                    )
                        .into_response();
                }
            }
            let c = {
                let mut fleets = s.fleets.write().expect("fleets");
                let mut mcp = s.mcp.write().expect("mcp");
                connect::commit(prepared, s.hub.agents(), &mut fleets, &mut mcp)
            };
            tracing::info!(
                by = %principal.agent_id,
                trust = %trust.as_str(),
                proof = %proof.as_str(),
                id = %c.id,
                "POST /agents/connect"
            );
            Json(serde_json::json!({
                "ok": true,
                "id": c.id,
                "agents": s.hub.agents().ids(),
                "mcp": c.mcp,
                "coop_trust": {
                    "band": trust.as_str(),
                    "proof": proof.as_str(),
                    "agent_id": principal.agent_id,
                },
            }))
            .into_response()
        }
        Err(msg) => {
            let status = if msg.starts_with("upstream") {
                axum::http::StatusCode::BAD_GATEWAY
            } else {
                axum::http::StatusCode::BAD_REQUEST
            };
            (status, Json(serde_json::json!({ "error": msg }))).into_response()
        }
    }
}
