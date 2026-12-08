//! Coop auth hub — thin HTTP over [`HubService`].

use anyhow::Result;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use coop_a2a::card::McpBinding;
use coop_a2a::connect::{self, ConnectRequest};
use coop_a2a::hub::{HubError, HubService};
use coop_a2a::models::{auth_failure, JsonRpcRequest, JsonRpcResponse};
use coop_a2a::orchestrator_http::{build_card, connect_backends, mcp_bindings_from_orch};
use coop_application::OrchestratorConfig;
use coop_domain::Fleet;
use coop_identity::IdentityAuth;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use tower_http::cors::CorsLayer;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
struct Args {
    #[arg(long, default_value = "127.0.0.1:7090")]
    addr: SocketAddr,
}

#[derive(Clone)]
struct AppState {
    public_url: String,
    hub: HubService,
    auth: Arc<IdentityAuth>,
    fleets: Arc<RwLock<Vec<Fleet>>>,
    mcp: Arc<RwLock<Vec<McpBinding>>>,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let args = Args::parse();
    let orch = OrchestratorConfig::from_env()?;
    let agents = connect_backends(&orch).await?;
    let auth = Arc::new(IdentityAuth::from_env().await?);
    let state = AppState {
        public_url: format!("http://{}", args.addr),
        hub: HubService::new(auth.clone(), agents),
        auth,
        fleets: Arc::new(RwLock::new(orch.fleets.clone())),
        mcp: Arc::new(RwLock::new(mcp_bindings_from_orch(&orch))),
    };

    let app = Router::new()
        .route("/.well-known/agent.json", get(agent_card))
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({ "ok": true, "role": "auth_hub" })) }),
        )
        .route("/whoami", get(whoami))
        .route("/fleets", get(list_fleets))
        .route("/fleets/{id}", get(get_fleet))
        .route("/agents/connect", post(connect_agent))
        .route("/a2a", post(a2a_rpc))
        .layer(CorsLayer::permissive())
        .with_state(state);

    tracing::info!("coop auth hub on http://{}", args.addr);
    axum::serve(tokio::net::TcpListener::bind(args.addr).await?, app).await?;
    Ok(())
}

async fn agent_card(State(s): State<AppState>) -> impl IntoResponse {
    let mcp = s.mcp.read().expect("mcp").clone();
    Json(build_card(&s.public_url, s.hub.agents(), &s.auth, &mcp))
}

async fn list_fleets(State(s): State<AppState>) -> impl IntoResponse {
    Json(serde_json::json!({ "fleets": s.fleets.read().expect("fleets").clone() }))
}

async fn get_fleet(
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    match s.fleets.read().expect("fleets").iter().find(|f| f.id == id) {
        Some(f) => Json(serde_json::json!(f)).into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": format!("unknown fleet `{id}`") })),
        )
            .into_response(),
    }
}

async fn connect_agent(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectRequest>,
) -> impl IntoResponse {
    let (principal, _) = match s.auth.authenticate(&headers) {
        Ok(p) => p,
        Err(e) => {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    if !connect::may_connect(&principal.roles) {
        return (
            axum::http::StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "operator (or admin/service) role required" })),
        )
            .into_response();
    }

    match connect::prepare(body).await {
        Ok(prepared) => {
            let c = {
                let mut fleets = s.fleets.write().expect("fleets");
                let mut mcp = s.mcp.write().expect("mcp");
                connect::commit(prepared, s.hub.agents(), &mut fleets, &mut mcp)
            };
            tracing::info!(by = %principal.agent_id, id = %c.id, "POST /agents/connect");
            Json(serde_json::json!({
                "ok": true,
                "id": c.id,
                "agents": s.hub.agents().ids(),
                "mcp": c.mcp,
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

async fn whoami(State(s): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let (principal, proof) = match s.auth.authenticate(&headers) {
        Ok(p) => p,
        Err(e) => {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    Json(serde_json::json!({
        "agent_id": principal.agent_id,
        "tenant_id": principal.tenant_id,
        "roles": principal.roles,
        "trust": principal.trust_score(proof).as_str(),
        "proof": proof,
    }))
    .into_response()
}

async fn a2a_rpc(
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
        Err(HubError::Auth {
            status,
            code,
            message,
        }) => (status, Json(JsonRpcResponse::err(id, code, message))).into_response(),
        Err(HubError::BadRequest { code, message }) => (
            axum::http::StatusCode::BAD_REQUEST,
            Json(JsonRpcResponse::err(id, code, message)),
        )
            .into_response(),
        Err(HubError::Upstream { message }) => (
            axum::http::StatusCode::BAD_GATEWAY,
            Json(JsonRpcResponse::err(id, -32002, message)),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::{HeaderValue, StatusCode};
    use coop_a2a::agent_backend::AgentRegistry;
    use coop_identity::{ApiKeyDirectory, MtlsDirectory};

    fn state() -> AppState {
        let auth = Arc::new(IdentityAuth::new(
            ApiKeyDirectory::demo(),
            None,
            Some(MtlsDirectory::demo()),
        ));
        AppState {
            public_url: "http://127.0.0.1:7090".into(),
            hub: HubService::new(auth.clone(), AgentRegistry::default()),
            auth,
            fleets: Arc::new(RwLock::new(vec![])),
            mcp: Arc::new(RwLock::new(vec![])),
        }
    }

    async fn introspect(headers: HeaderMap) -> (StatusCode, serde_json::Value) {
        let response = whoami(State(state()), headers).await.into_response();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn whoami_ok() {
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("reader-demo-key"));
        let (status, body) = introspect(headers).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["agent_id"], "reader");
        let (status, _) = introspect(HeaderMap::new()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn connect_rejects_reader() {
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("reader-demo-key"));
        let body = ConnectRequest {
            id: None,
            base_url: "http://127.0.0.1:9".into(),
            auth_secret: "x".into(),
            kind: None,
            skills: None,
            fleet_id: None,
            for_agent: None,
        };
        let res = connect_agent(State(state()), headers, Json(body))
            .await
            .into_response();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
    }
}
