//! Graph definition and overlay binding HTTP (Registry BC).

use super::super::{json_error, require_scope, require_store, AppState};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use coop_domain::Scope;
use coop_graph::{GraphDef, OverlayBinding};
use serde_json::json;

pub async fn put_graph(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(mut body): Json<GraphDef>,
) -> Response {
    if let Err(resp) = require_scope(&s, &headers, Scope::AgentRegister, "graph.put").await {
        return resp;
    }
    let store = match require_store(&s, "graph writes") {
        Ok(store) => store,
        Err(resp) => return resp,
    };
    body.id = id;
    match store.put_graph(&body).await {
        Ok(()) => reload_and_ok(&s, json!({ "id": body.id })).await,
        Err(e) => store_write_error(e),
    }
}

pub async fn get_graph(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_scope(&s, &headers, Scope::AgentRead, "graph.get").await {
        return resp;
    }
    let store = match require_store(&s, "graph reads") {
        Ok(store) => store,
        Err(resp) => return resp,
    };
    match store.get_graph(&id).await {
        Ok(Some(def)) => Json(def).into_response(),
        Ok(None) => json_error(StatusCode::NOT_FOUND, format!("unknown graph `{id}`")),
        Err(e) => json_error(StatusCode::SERVICE_UNAVAILABLE, e.to_string()),
    }
}

pub async fn delete_graph(
    State(s): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_scope(&s, &headers, Scope::AgentRegister, "graph.delete").await {
        return resp;
    }
    let store = match require_store(&s, "graph writes") {
        Ok(store) => store,
        Err(resp) => return resp,
    };
    match store.delete_graph(&id).await {
        Ok(()) => reload_and_ok(&s, json!({ "deleted": id })).await,
        Err(e) => store_write_error(e),
    }
}

pub async fn put_overlay(
    State(s): State<AppState>,
    Path((agent, skill)): Path<(String, String)>,
    headers: HeaderMap,
    Json(mut body): Json<OverlayBinding>,
) -> Response {
    if let Err(resp) = require_scope(&s, &headers, Scope::AgentRegister, "overlay.put").await {
        return resp;
    }
    if s.hub.agents().get(&agent).is_none() {
        return json_error(StatusCode::BAD_REQUEST, format!("unknown agent `{agent}`"));
    }
    let store = match require_store(&s, "overlay writes") {
        Ok(store) => store,
        Err(resp) => return resp,
    };
    body.agent = agent;
    body.skill = skill;
    body.graph = body.graph.trim().to_string();
    match store.put_overlay(&body).await {
        Ok(()) => {
            reload_and_ok(
                &s,
                json!({ "agent": body.agent, "skill": body.skill, "graph": body.graph }),
            )
            .await
        }
        Err(e) => store_write_error(e),
    }
}

pub async fn list_overlays(
    State(s): State<AppState>,
    Path(agent): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_scope(&s, &headers, Scope::AgentRead, "overlay.list").await {
        return resp;
    }
    let store = match require_store(&s, "overlay reads") {
        Ok(store) => store,
        Err(resp) => return resp,
    };
    match store.list_agent_overlays(&agent).await {
        Ok(overlays) => Json(overlays).into_response(),
        Err(e) => json_error(StatusCode::SERVICE_UNAVAILABLE, e.to_string()),
    }
}

pub async fn delete_overlay(
    State(s): State<AppState>,
    Path((agent, skill)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_scope(&s, &headers, Scope::AgentRegister, "overlay.delete").await {
        return resp;
    }
    let store = match require_store(&s, "overlay writes") {
        Ok(store) => store,
        Err(resp) => return resp,
    };
    match store.delete_overlay(&agent, &skill).await {
        Ok(()) => reload_and_ok(&s, json!({ "deleted": { "agent": agent, "skill": skill } })).await,
        Err(e) => store_write_error(e),
    }
}

fn store_write_error(e: anyhow::Error) -> Response {
    let msg = format!("{e:#}");
    let status = if msg.contains("put graph")
        || msg.contains("put overlay")
        || msg.contains("delete graph")
        || msg.contains("delete overlay")
        || msg.contains("redis")
        || msg.contains("connection")
    {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::BAD_REQUEST
    };
    json_error(status, e.to_string())
}

async fn reload_and_ok(s: &AppState, body: serde_json::Value) -> Response {
    if let Err(e) = s.hub.reload_graphs().await {
        return json_error(StatusCode::SERVICE_UNAVAILABLE, e.to_string());
    }
    (StatusCode::OK, Json(body)).into_response()
}
