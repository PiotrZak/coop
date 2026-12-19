//! Result / run read HTTP — schema=2 `coop:result:*` / `coop:run:*` with AuthZ.

use super::scope_gate::require_scope;
use super::AppState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use coop_domain::{Fleet, Principal, Scope};
use coop_store::StoredRun;
use serde_json::json;

pub async fn get_result(
    State(s): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(task_id): axum::extract::Path<String>,
) -> impl IntoResponse {
    let (principal, _, _) = match require_scope(&s, &headers, Scope::TaskRead, "results.get").await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(store) = &s.store else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "result store requires Redis (COOP_REDIS_URL)" })),
        )
            .into_response();
    };
    if let Err(e) = s.hub.sync_fleets().await {
        tracing::warn!(error = %e, "fleet sync before result read failed");
    }
    match store.results().get(&task_id).await {
        Ok(Some(r)) => {
            if !can_read_result(&principal, &r, &s.fleets.read().expect("fleets")) {
                return (StatusCode::FORBIDDEN, Json(json!({ "error": "forbidden" })))
                    .into_response();
            }
            Json(r).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("unknown result `{task_id}`") })),
        )
            .into_response(),
        Err(e) => {
            tracing::warn!(error = %e, %task_id, "get result failed");
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": "result store read failed" })),
            )
                .into_response()
        }
    }
}

pub async fn get_run(
    State(s): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(workflow_id): axum::extract::Path<String>,
) -> impl IntoResponse {
    let (principal, _, _) = match require_scope(&s, &headers, Scope::FleetRunRead, "runs.get").await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(store) = &s.store else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "run store requires Redis (COOP_REDIS_URL)" })),
        )
            .into_response();
    };
    if let Err(e) = s.hub.sync_fleets().await {
        tracing::warn!(error = %e, "fleet sync before run read failed");
    }
    match store.runs().get(&workflow_id).await {
        Ok(Some(r)) => {
            if !can_read_run(&principal, &r, &s.fleets.read().expect("fleets")) {
                return (StatusCode::FORBIDDEN, Json(json!({ "error": "forbidden" })))
                    .into_response();
            }
            Json(r).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("unknown run `{workflow_id}`") })),
        )
            .into_response(),
        Err(e) => {
            tracing::warn!(error = %e, %workflow_id, "get run failed");
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": "run store read failed" })),
            )
                .into_response()
        }
    }
}

fn can_read_result(principal: &Principal, r: &coop_store::StoredResult, fleets: &[Fleet]) -> bool {
    if r.principal_id.as_deref() == Some(principal.agent_id.as_str()) {
        return true;
    }
    if let (Some(stored_agent), Some(caller)) = (r.agent_id.as_deref(), principal.mapped_agent_id())
    {
        if stored_agent == caller {
            return true;
        }
    }
    let Some(fleet_id) = r.fleet_id.as_deref() else {
        return false;
    };
    if principal.has_fleet_scope(fleet_id) {
        return true;
    }
    principal
        .mapped_agent_id()
        .map(|caller| {
            fleets
                .iter()
                .any(|f| f.id == fleet_id && f.contains_active(caller))
        })
        .unwrap_or(false)
}

fn can_read_run(principal: &Principal, r: &StoredRun, fleets: &[Fleet]) -> bool {
    if principal.has_fleet_scope(&r.fleet_id) {
        return true;
    }
    principal
        .mapped_agent_id()
        .map(|caller| {
            fleets
                .iter()
                .any(|f| f.id == r.fleet_id && f.contains_active(caller))
        })
        .unwrap_or(false)
}
