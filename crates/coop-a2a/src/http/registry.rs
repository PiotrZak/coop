//! Registry HTTP — Agent Card, fleets, connect.

use super::AppState;
use crate::auth_audit::audit_decision;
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

pub async fn list_fleets(State(s): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let (principal, evidence, decision) =
        match s.auth.authorize_decision(&headers, Scope::FleetRead).await {
            Ok(v) => v,
            Err(e) => {
                let msg = e.to_string();
                let (status, _) = auth_failure(&msg);
                return (status, Json(serde_json::json!({ "error": msg }))).into_response();
            }
        };
    audit_decision("fleet.list", &decision);
    if !decision.allowed {
        return (
            axum::http::StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": decision.reason.map(|r| r.as_str()).unwrap_or("denied")
            })),
        )
            .into_response();
    }

    let fleets = if let Some(store) = &s.store {
        match store.fleets().list_fleets().await {
            Ok(fleets) => fleets,
            Err(e) => {
                return (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    Json(serde_json::json!({
                        "error": format!("stale_authorization_state: {e}")
                    })),
                )
                    .into_response();
            }
        }
    } else {
        s.fleets.read().expect("fleets").clone()
    };

    let visible: Vec<_> = fleets
        .into_iter()
        .filter(|f| roster_visible(&principal, f))
        .collect();

    let _ = evidence;
    Json(serde_json::json!({ "fleets": visible })).into_response()
}

fn roster_visible(principal: &coop_domain::Principal, f: &Fleet) -> bool {
    f.is_active()
        && !f.is_empty_roster()
        && (principal.has_fleet_scope(&f.id)
            || principal
                .mapped_agent_id()
                .is_some_and(|id| f.contains_active(id)))
}

pub async fn get_fleet(
    State(s): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    let (principal, evidence, decision) =
        match s.auth.authorize_decision(&headers, Scope::FleetRead).await {
            Ok(v) => v,
            Err(e) => {
                let msg = e.to_string();
                let (status, _) = auth_failure(&msg);
                return (status, Json(serde_json::json!({ "error": msg }))).into_response();
            }
        };
    audit_decision("fleet.get", &decision);
    if !decision.allowed {
        return (
            axum::http::StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": decision.reason.map(|r| r.as_str()).unwrap_or("denied")
            })),
        )
            .into_response();
    }
    let _ = evidence;

    let fleet = if let Some(store) = &s.store {
        match store.fleets().get_fleet(&id).await {
            Ok(Some(f)) => Some(f),
            Ok(None) => None,
            Err(e) => {
                return (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    Json(serde_json::json!({
                        "error": format!("stale_authorization_state: {e}")
                    })),
                )
                    .into_response();
            }
        }
    } else {
        s.fleets
            .read()
            .expect("fleets")
            .iter()
            .find(|f| f.id == id)
            .cloned()
    };

    let Some(fleet) = fleet else {
        return (
            axum::http::StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "fleet_not_found" })),
        )
            .into_response();
    };

    if !roster_visible(&principal, &fleet) {
        return (
            axum::http::StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "not_fleet_member" })),
        )
            .into_response();
    }

    Json(serde_json::json!(fleet)).into_response()
}

pub async fn connect_agent(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectRequest>,
) -> impl IntoResponse {
    // Identity BC: agent:register permission + High assurance (or COOP_DEV_ASSURANCE_RELAX).
    let (principal, evidence, decision) = match s
        .auth
        .authorize_decision(&headers, Scope::AgentRegister)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    audit_decision("agent.connect", &decision);
    if !decision.allowed {
        return (
            axum::http::StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": decision.reason.map(|r| r.as_str()).unwrap_or("denied")
            })),
        )
            .into_response();
    }
    let trust = evidence.assurance;
    let proof = evidence.method;

    // Authorize the requested fleet before mutating roster (incl. implicit create).
    if let Some(fleet_id) = body
        .fleet_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Err(resp) = authorize_connect_fleet(&s, &principal, fleet_id, trust).await {
            return resp;
        }
    }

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
                    "assurance": trust.as_str(),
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

async fn authorize_connect_fleet(
    s: &AppState,
    principal: &coop_domain::Principal,
    fleet_id: &str,
    assurance: coop_domain::AssuranceLevel,
) -> Result<(), axum::response::Response> {
    if let Err(e) = s.hub.sync_fleets().await {
        return Err((
            e.http_status(),
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response());
    }
    let exists = s
        .fleets
        .read()
        .expect("fleets")
        .iter()
        .any(|f| f.id == fleet_id);
    if exists {
        match s
            .hub
            .check_fleet_member(principal, fleet_id, assurance)
            .await
        {
            Ok(d) => {
                audit_decision("agent.connect.fleet", &d);
                Ok(())
            }
            Err(e) => Err((
                e.http_status(),
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()),
        }
    } else {
        // Implicit create — need fleet:create; scoped Service/Admin must grant this fleet id.
        if principal.authorize(Scope::FleetCreate).is_err() {
            return Err((
                axum::http::StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "fleet_create_denied" })),
            )
                .into_response());
        }
        if principal.is_service_or_admin()
            && !principal.fleet_ids.is_empty()
            && !principal.has_fleet_scope(fleet_id)
        {
            return Err((
                axum::http::StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error": "fleet_scope_denied",
                    "fleet_id": fleet_id
                })),
            )
                .into_response());
        }
        Ok(())
    }
}
