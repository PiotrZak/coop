//! Routing HTTP — A2A `message/send`.

use super::AppState;
use crate::models::{JsonRpcRequest, JsonRpcResponse};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;

pub async fn a2a_rpc(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<JsonRpcRequest>,
) -> impl IntoResponse {
    if req.method != "message/send" {
        return Json(JsonRpcResponse::err(
            req.id,
            -32601,
            format!("method not found: {}", req.method),
        ))
        .into_response();
    }
    let id = req.id.clone();
    match s.hub.handle_message_send(&headers, req).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => e.into_rpc_response(id),
    }
}
