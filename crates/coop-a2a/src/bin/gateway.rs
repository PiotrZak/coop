//! Coop auth hub — thin HTTP over [`HubService`].

use anyhow::{bail, Result};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use coop_a2a::card::AgentCard;
use coop_a2a::hub::{HubError, HubService};
use coop_a2a::models::{auth_failure, JsonRpcRequest, JsonRpcResponse};
use coop_a2a::orchestrator_http::{build_card, connect_backends};
use coop_identity::IdentityAuth;
use coop_store::{bootstrap, CoopStore};
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
struct Args {
    #[arg(long, default_value = "127.0.0.1:7090")]
    addr: SocketAddr,
}

#[derive(Clone)]
struct AppState {
    card: AgentCard,
    hub: HubService,
    auth: Arc<IdentityAuth>,
    fleets: Vec<coop_domain::Fleet>,
    store: Option<Arc<CoopStore>>,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let args = Args::parse();
    let boot = bootstrap().await?;
    if !boot.orch.has_upstream() {
        bail!(
            "set at least one upstream: AGENTS_SERVICE_URL (+ AGENTS_INTERNAL_SECRET), MAS_BASE_URL, COOP_MCP_URL, or COOP_PEERS_JSON"
        );
    }
    let agents = connect_backends(&boot.orch).await?;
    let auth = Arc::new(boot.auth);
    let card = build_card(&format!("http://{}", args.addr), &boot.orch, &auth);
    let hub = HubService::new(auth.clone(), agents);
    let fleets = boot.orch.fleets.clone();

    let app = Router::new()
        .route(
            "/.well-known/agent.json",
            get(|State(s): State<AppState>| async move { Json(s.card) }),
        )
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({ "ok": true, "role": "auth_hub" })) }),
        )
        .route("/whoami", get(whoami))
        .route("/fleets", get(list_fleets))
        .route("/fleets/{id}", get(get_fleet))
        .route("/a2a", post(a2a_rpc))
        .layer(CorsLayer::permissive())
        .with_state(AppState {
            card,
            hub,
            auth,
            fleets,
            store: boot.store,
        });

    tracing::info!("coop auth hub on http://{}", args.addr);
    axum::serve(tokio::net::TcpListener::bind(args.addr).await?, app).await?;
    Ok(())
}

async fn list_fleets(State(state): State<AppState>) -> impl IntoResponse {
    if let Some(store) = &state.store {
        match store.fleets().list_fleets().await {
            Ok(fleets) => return Json(serde_json::json!({ "fleets": fleets })),
            Err(e) => tracing::warn!(error = %e, "Redis fleet list failed; using memory"),
        }
    }
    Json(serde_json::json!({ "fleets": state.fleets }))
}

async fn get_fleet(
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    if let Some(store) = &state.store {
        match store.fleets().get_fleet(&id).await {
            Ok(Some(f)) => return Json(serde_json::json!(f)).into_response(),
            Ok(None) => {}
            Err(e) => tracing::warn!(error = %e, "Redis get fleet failed; using memory"),
        }
    }
    match state.fleets.iter().find(|f| f.id == id) {
        Some(f) => Json(serde_json::json!(f)).into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": format!("unknown fleet `{id}`") })),
        )
            .into_response(),
    }
}

/// Authenticated identity introspection — AuthN only, no skill / Lindle.
async fn whoami(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let (principal, proof) = match state.auth.authenticate(&headers).await {
        Ok(p) => p,
        Err(e) => {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };

    let trust = principal.trust_score(proof);

    Json(serde_json::json!({
        "agent_id": principal.agent_id,
        "tenant_id": principal.tenant_id,
        "roles": principal.roles,
        "trust": trust.as_str(),
        "proof": proof,
    }))
    .into_response()
}

async fn a2a_rpc(
    State(state): State<AppState>,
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
    match state.hub.handle_message_send(&headers, req).await {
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
            card: AgentCard {
                name: String::new(),
                description: String::new(),
                url: String::new(),
                version: String::new(),
                skills: vec![],
                security: vec![],
            },
            hub: HubService::new(auth.clone(), AgentRegistry::default()),
            auth,
            fleets: vec![],
            store: None,
        }
    }

    async fn introspect(headers: HeaderMap) -> (StatusCode, serde_json::Value) {
        let response = whoami(State(state()), headers).await.into_response();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn whoami_authenticates_without_skill_authorization() {
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("reader-demo-key"));
        let (status, body) = introspect(headers).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["agent_id"], "reader");
        assert_eq!(body["roles"], serde_json::json!(["reader"]));
        assert_eq!(body["trust"], "low");
        assert_eq!(body["proof"], "shared_secret");

        let (status, _) = introspect(HeaderMap::new()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn whoami_reports_mtls_proof_and_trust() {
        let mut headers = HeaderMap::new();
        headers.insert("x-ssl-client-verify", HeaderValue::from_static("SUCCESS"));
        headers.insert(
            "x-ssl-client-s-dn",
            HeaderValue::from_static("CN=agent-a.agents.local"),
        );
        let (status, body) = introspect(headers).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["agent_id"], "agent-a");
        assert_eq!(body["trust"], "high");
        assert_eq!(body["proof"], "mtls");
    }
}
