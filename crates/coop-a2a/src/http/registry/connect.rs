//! Registry HTTP — Identity-gated agent connect (Registry BC).

use super::super::scope_gate::require_scope;
use super::super::AppState;
use crate::auth_audit::audit_decision;
use crate::connect::{self, ConnectRequest};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use coop_domain::{validate_fleet_id, Fleet, Principal, Scope};

pub async fn connect_agent(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectRequest>,
) -> impl IntoResponse {
    // Identity BC: agent:register permission + High assurance (or COOP_DEV_ASSURANCE_RELAX).
    let (principal, evidence, _decision) =
        match require_scope(&s, &headers, Scope::AgentRegister, "agent.connect").await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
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
                        StatusCode::INTERNAL_SERVER_ERROR,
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
                StatusCode::BAD_GATEWAY
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, Json(serde_json::json!({ "error": msg }))).into_response()
        }
    }
}

async fn authorize_connect_fleet(
    s: &AppState,
    principal: &Principal,
    fleet_id: &str,
    assurance: coop_domain::AssuranceLevel,
) -> Result<(), axum::response::Response> {
    if let Err(msg) = validate_fleet_id(fleet_id) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response());
    }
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
    } else if implicit_fleet_create_allowed() {
        // Implicit create — need fleet:create; scoped Service/Admin must grant this fleet id.
        // AgentRegister already enforced High assurance.
        tracing::warn!(
            fleet_id = %fleet_id,
            "implicit fleet create on connect (deprecated; prefer POST /fleets)"
        );
        if principal.authorize(Scope::FleetCreate).is_err() {
            return Err((
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "fleet_create_denied" })),
            )
                .into_response());
        }
        if principal.is_service_or_admin()
            && !principal.fleet_ids.is_empty()
            && !principal.has_fleet_scope(fleet_id)
        {
            return Err((
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error": "fleet_scope_denied",
                    "fleet_id": fleet_id
                })),
            )
                .into_response());
        }
        Ok(())
    } else {
        Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "error": "fleet_not_found",
                "fleet_id": fleet_id,
                "hint": "POST /fleets first, or set COOP_ALLOW_IMPLICIT_FLEET_CREATE=1"
            })),
        )
            .into_response())
    }
}

fn implicit_fleet_create_allowed() -> bool {
    // Default on for one-release migration; set `=0` to require POST /fleets.
    match std::env::var("COOP_ALLOW_IMPLICIT_FLEET_CREATE") {
        Ok(v) => {
            let v = v.trim();
            !(v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off"))
        }
        Err(_) => true,
    }
}
