//! Registry HTTP — Agent Card, fleets lifecycle, connect.

use super::AppState;
use crate::auth_audit::audit_decision;
use crate::connect::{self, ConnectRequest};
use crate::models::auth_failure;
use crate::registry_http::build_card;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use coop_domain::{validate_fleet_id, Fleet, FleetAgent, FleetStatus, Principal, Scope};
use serde::Deserialize;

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
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": decision.reason.map(|r| r.as_str()).unwrap_or("denied")
            })),
        )
            .into_response();
    }

    let fleets = match load_fleets(&s).await {
        Ok(f) => f,
        Err(resp) => return resp,
    };

    let visible: Vec<_> = fleets
        .into_iter()
        .filter(|f| roster_visible(&principal, f))
        .collect();

    let _ = evidence;
    Json(serde_json::json!({ "fleets": visible })).into_response()
}

/// Member sees active fleets they belong to; scoped Admin/Service sees granted fleets
/// (including empty — setup ops per PLAN_FLEETS).
fn roster_visible(principal: &Principal, f: &Fleet) -> bool {
    if principal.has_fleet_scope(&f.id) {
        return true;
    }
    f.is_active()
        && !f.is_empty_roster()
        && principal
            .mapped_agent_id()
            .is_some_and(|id| f.contains_active(id))
}

pub async fn get_fleet(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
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
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": decision.reason.map(|r| r.as_str()).unwrap_or("denied")
            })),
        )
            .into_response();
    }
    let _ = evidence;

    let Some(fleet) = (match load_fleet(&s, &id).await {
        Ok(f) => f,
        Err(resp) => return resp,
    }) else {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "fleet_not_found" })),
        )
            .into_response();
    };

    if !roster_visible(&principal, &fleet) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "not_fleet_member" })),
        )
            .into_response();
    }

    Json(serde_json::json!(fleet)).into_response()
}

#[derive(Debug, Deserialize)]
pub struct CreateFleetBody {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub members: Vec<CreateFleetMember>,
}

#[derive(Debug, Deserialize)]
pub struct CreateFleetMember {
    pub id: String,
    #[serde(default)]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PatchFleetBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpsertMemberBody {
    #[serde(default)]
    pub tenant: Option<String>,
}

/// `POST /fleets` — High + `fleet:create` (PLAN_FLEETS).
pub async fn create_fleet(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateFleetBody>,
) -> impl IntoResponse {
    let (principal, decision) = match authorize_scope(&s, &headers, Scope::FleetCreate).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    audit_decision("fleet.create", &decision);

    let id = body.id.trim().to_string();
    if let Err(msg) = validate_fleet_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response();
    }
    // Optional create-only precondition.
    if let Some(expected) = parse_if_match(&headers) {
        if expected != 0 {
            return (
                StatusCode::PRECONDITION_FAILED,
                Json(serde_json::json!({
                    "error": "if_match_must_be_0_on_create",
                    "if_match": expected
                })),
            )
                .into_response();
        }
    }

    if load_fleet(&s, &id).await.ok().flatten().is_some() {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": "fleet_exists", "id": id })),
        )
            .into_response();
    }

    let mut fleet = Fleet::new(&id);
    if let Some(name) = body
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
    {
        fleet.name = Some(name);
    }
    for m in body.members {
        let mid = m.id.trim();
        if mid.is_empty() {
            continue;
        }
        if fleet.contains(mid) {
            continue;
        }
        let agent = match m.tenant.filter(|t| !t.trim().is_empty()) {
            Some(tenant) => FleetAgent::agent(mid, tenant),
            None => FleetAgent::system(mid),
        };
        fleet.agents.push(agent);
    }
    fleet.revision = 1;

    if let Err(resp) = persist_fleet(&s, &fleet).await {
        return resp;
    }
    tracing::info!(
        event = "fleet.created",
        actor = %principal.agent_id,
        fleet_id = %fleet.id,
        revision = fleet.revision,
        "fleet.mutation"
    );
    (StatusCode::CREATED, Json(serde_json::json!(fleet))).into_response()
}

/// `PATCH /fleets/{id}` — High + `fleet:manage` + explicit fleet grant.
pub async fn patch_fleet(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<PatchFleetBody>,
) -> impl IntoResponse {
    let (principal, decision) = match authorize_scope(&s, &headers, Scope::FleetManage).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    audit_decision("fleet.patch", &decision);

    if let Err(resp) = require_fleet_grant(&principal, &id) {
        return resp;
    }

    let Some(mut fleet) = (match load_fleet(&s, &id).await {
        Ok(f) => f,
        Err(resp) => return resp,
    }) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "fleet_not_found" })),
        )
            .into_response();
    };

    if let Err(resp) = require_if_match(&headers, fleet.revision) {
        return resp;
    }

    let mut changed = false;
    if let Some(name) = body.name {
        let name = name.trim().to_string();
        let next = if name.is_empty() { None } else { Some(name) };
        if fleet.name != next {
            fleet.name = next;
            changed = true;
        }
    }
    if let Some(status_raw) = body.status.as_deref() {
        let status = match status_raw.trim().to_ascii_lowercase().as_str() {
            "active" => FleetStatus::Active,
            "suspended" => FleetStatus::Suspended,
            "archived" => FleetStatus::Archived,
            other => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "error": "invalid_status",
                        "status": other
                    })),
                )
                    .into_response();
            }
        };
        if fleet.status != status {
            fleet.status = status;
            changed = true;
        }
    }
    if changed {
        fleet.bump_revision();
    }

    if let Err(resp) = persist_fleet(&s, &fleet).await {
        return resp;
    }
    tracing::info!(
        event = "fleet.updated",
        actor = %principal.agent_id,
        fleet_id = %fleet.id,
        revision = fleet.revision,
        status = %fleet.status.as_str(),
        "fleet.mutation"
    );
    Json(serde_json::json!(fleet)).into_response()
}

/// `PUT /fleets/{id}/members/{agent}` — add / reactivate (idempotent).
pub async fn put_fleet_member(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((id, agent)): Path<(String, String)>,
    body: Option<Json<UpsertMemberBody>>,
) -> impl IntoResponse {
    let (principal, decision) = match authorize_scope(&s, &headers, Scope::FleetMemberManage).await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    audit_decision("fleet.member.put", &decision);

    if let Err(resp) = require_fleet_grant(&principal, &id) {
        return resp;
    }

    let Some(mut fleet) = (match load_fleet(&s, &id).await {
        Ok(f) => f,
        Err(resp) => return resp,
    }) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "fleet_not_found" })),
        )
            .into_response();
    };

    if let Err(resp) = require_if_match(&headers, fleet.revision) {
        return resp;
    }

    let agent = agent.trim();
    if agent.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "agent id required" })),
        )
            .into_response();
    }
    let tenant = body
        .and_then(|Json(b)| b.tenant)
        .filter(|t| !t.trim().is_empty());
    let member = match tenant {
        Some(t) => FleetAgent::agent(agent, t),
        None => FleetAgent::system(agent),
    };
    let changed = fleet.upsert_member(member);
    if let Err(resp) = persist_fleet(&s, &fleet).await {
        return resp;
    }
    tracing::info!(
        event = if changed {
            "fleet.member.added"
        } else {
            "fleet.member.reactivated"
        },
        actor = %principal.agent_id,
        fleet_id = %fleet.id,
        agent_id = %agent,
        revision = fleet.revision,
        "fleet.mutation"
    );
    Json(serde_json::json!(fleet)).into_response()
}

/// `DELETE /fleets/{id}/members/{agent}` — suspend (idempotent).
pub async fn delete_fleet_member(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((id, agent)): Path<(String, String)>,
) -> impl IntoResponse {
    let (principal, decision) = match authorize_scope(&s, &headers, Scope::FleetMemberManage).await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    audit_decision("fleet.member.delete", &decision);

    if let Err(resp) = require_fleet_grant(&principal, &id) {
        return resp;
    }

    let Some(mut fleet) = (match load_fleet(&s, &id).await {
        Ok(f) => f,
        Err(resp) => return resp,
    }) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "fleet_not_found" })),
        )
            .into_response();
    };

    if let Err(resp) = require_if_match(&headers, fleet.revision) {
        return resp;
    }

    let agent = agent.trim();
    let _ = fleet.suspend_member(agent);
    if let Err(resp) = persist_fleet(&s, &fleet).await {
        return resp;
    }
    tracing::info!(
        event = "fleet.member.suspended",
        actor = %principal.agent_id,
        fleet_id = %fleet.id,
        agent_id = %agent,
        revision = fleet.revision,
        "fleet.mutation"
    );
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
            StatusCode::FORBIDDEN,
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

async fn authorize_scope(
    s: &AppState,
    headers: &HeaderMap,
    scope: Scope,
) -> Result<(Principal, coop_domain::AuthorizationDecision), axum::response::Response> {
    let (principal, _evidence, decision) = s
        .auth
        .authorize_decision(headers, scope)
        .await
        .map_err(|e| {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            (status, Json(serde_json::json!({ "error": msg }))).into_response()
        })?;
    if !decision.allowed {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": decision.reason.map(|r| r.as_str()).unwrap_or("denied")
            })),
        )
            .into_response());
    }
    Ok((principal, decision))
}

fn require_fleet_grant(
    principal: &Principal,
    fleet_id: &str,
) -> Result<(), axum::response::Response> {
    if principal.has_fleet_scope(fleet_id) {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "fleet_scope_denied",
                "fleet_id": fleet_id
            })),
        )
            .into_response())
    }
}

fn parse_if_match(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(axum::http::header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().trim_matches('"'))
        .and_then(|s| s.parse().ok())
}

fn require_if_match(headers: &HeaderMap, current: u64) -> Result<(), axum::response::Response> {
    let Some(expected) = parse_if_match(headers) else {
        return Err((
            StatusCode::PRECONDITION_REQUIRED,
            Json(serde_json::json!({
                "error": "if_match_required",
                "revision": current
            })),
        )
            .into_response());
    };
    if expected != current {
        return Err((
            StatusCode::PRECONDITION_FAILED,
            Json(serde_json::json!({
                "error": "revision_mismatch",
                "expected": expected,
                "revision": current
            })),
        )
            .into_response());
    }
    Ok(())
}

async fn load_fleets(s: &AppState) -> Result<Vec<Fleet>, axum::response::Response> {
    if let Some(store) = &s.store {
        store.fleets().list_fleets().await.map_err(|e| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({
                    "error": format!("stale_authorization_state: {e}")
                })),
            )
                .into_response()
        })
    } else {
        Ok(s.fleets.read().expect("fleets").clone())
    }
}

async fn load_fleet(s: &AppState, id: &str) -> Result<Option<Fleet>, axum::response::Response> {
    if let Some(store) = &s.store {
        store.fleets().get_fleet(id).await.map_err(|e| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({
                    "error": format!("stale_authorization_state: {e}")
                })),
            )
                .into_response()
        })
    } else {
        Ok(s.fleets
            .read()
            .expect("fleets")
            .iter()
            .find(|f| f.id == id)
            .cloned())
    }
}

async fn persist_fleet(s: &AppState, fleet: &Fleet) -> Result<(), axum::response::Response> {
    if let Some(store) = &s.store {
        if let Err(e) = store.fleets().put_fleet(fleet).await {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("persist_failed: {e}") })),
            )
                .into_response());
        }
    }
    let mut fleets = s.fleets.write().expect("fleets");
    if let Some(existing) = fleets.iter_mut().find(|f| f.id == fleet.id) {
        *existing = fleet.clone();
    } else {
        fleets.push(fleet.clone());
    }
    Ok(())
}
