//! Coop auth hub — thin HTTP router over Identity / Registry / Routing handlers.

use anyhow::Result;
use axum::routing::{get, post, put};
use axum::Router;
use clap::Parser;
use coop_a2a::http::{
    a2a_rpc, agent_card, connect_agent, create_fleet, create_principal, delete_fleet_member,
    get_fleet, get_principal, health, list_fleets, mint_api_credential, patch_fleet,
    patch_principal, put_fleet_member, ready, revoke_api_credential, whoami, AppState, ReadyState,
};
use coop_a2a::hub::HubService;
use coop_a2a::registry_http::{connect_backends, mcp_bindings_from_registry};
use coop_a2a::temporal_fleet::{self, TemporalFleetState};
use coop_store::bootstrap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
struct Args {
    /// Listen address. Cloud Run sets `PORT` — when unset, defaults to local `127.0.0.1:7090`.
    #[arg(long, default_value_t = default_listen_addr())]
    addr: SocketAddr,

    /// Worldwide Agentic Web static publish root (manifest, network, browser runtime).
    /// Defaults to `COOP_WAW_ROOT`, then `./static` next to the process cwd.
    #[arg(long, env = "COOP_WAW_ROOT")]
    waw_root: Option<PathBuf>,
}

fn resolve_waw_root(explicit: Option<PathBuf>) -> Option<PathBuf> {
    let candidates = [
        explicit,
        std::env::var_os("COOP_WAW_ROOT").map(PathBuf::from),
        Some(PathBuf::from("static")),
        Some(PathBuf::from("crates/coop-a2a/static")),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|p| p.join("agent-manifest.json").is_file())
}

fn default_listen_addr() -> SocketAddr {
    if let Ok(port) = std::env::var("PORT") {
        format!("0.0.0.0:{port}")
            .parse()
            .unwrap_or_else(|_| "0.0.0.0:8080".parse().expect("addr"))
    } else {
        "127.0.0.1:7090".parse().expect("addr")
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let args = Args::parse();
    tracing::info!(%args.addr, "starting coop-gateway");
    let boot = bootstrap().await?;
    let agents = connect_backends(&boot.registry).await?;
    let auth = Arc::new(boot.auth);
    let mut mcp = mcp_bindings_from_registry(&boot.registry);
    if let Some(store) = &boot.store {
        for binding in &mut mcp {
            (binding.fleet_id, binding.for_agent) =
                store.agents().get_mcp_scope(&binding.id).await?;
        }
    }
    let fleets = Arc::new(RwLock::new(boot.registry.fleets.clone()));
    let mut hub = HubService::new(auth.clone(), agents, fleets.clone());
    if let Some(store) = &boot.store {
        hub = hub.with_store(store.clone());
    }
    let state = AppState {
        public_url: format!("http://{}", args.addr),
        hub,
        auth,
        fleets,
        mcp: Arc::new(RwLock::new(mcp)),
        store: boot.store,
        connect_lock: Arc::new(tokio::sync::Mutex::new(())),
    };

    let temporal = TemporalFleetState::from_env(state.auth.clone(), state.hub.clone());
    let temporal_routes = Router::new()
        .route("/fleets/{id}/runs", post(temporal_fleet::fleet_start))
        .route(
            "/fleets/{id}/runs/{workflow_id}/signal",
            post(temporal_fleet::fleet_signal),
        )
        .route(
            "/fleets/{id}/runs/{workflow_id}",
            get(temporal_fleet::fleet_status),
        )
        .with_state(temporal.clone());

    let ready_routes = Router::new()
        .route("/ready", get(ready))
        .with_state(ReadyState {
            app: state.clone(),
            temporal,
        });

    let api = Router::new()
        .route("/.well-known/agent.json", get(agent_card))
        .route("/health", get(health))
        .route("/whoami", get(whoami))
        .route("/identity/principals", post(create_principal))
        .route(
            "/identity/principals/{id}",
            get(get_principal).patch(patch_principal),
        )
        .route(
            "/identity/principals/{id}/credentials/api",
            post(mint_api_credential),
        )
        .route(
            "/identity/credentials/api/{hash}/revoke",
            post(revoke_api_credential),
        )
        .route("/fleets", get(list_fleets).post(create_fleet))
        .route("/fleets/{id}", get(get_fleet).patch(patch_fleet))
        .route(
            "/fleets/{id}/members/{agent}",
            put(put_fleet_member).delete(delete_fleet_member),
        )
        .route("/agents/connect", post(connect_agent))
        .route("/a2a", post(a2a_rpc))
        .merge(ready_routes)
        .merge(temporal_routes)
        .with_state(state);

    // WAW MVP: same origin serves portable network + browser runtime + hub API.
    let app = if let Some(root) = resolve_waw_root(args.waw_root.clone()) {
        tracing::info!(path = %root.display(), "serving WAW static publish");
        let index = root.join("index.html");
        api.route_service("/coop_hub", ServeFile::new(index.clone()))
            .fallback_service(
                ServeDir::new(root).append_index_html_on_directories(true),
            )
            .layer(CorsLayer::permissive())
    } else {
        tracing::warn!("WAW static root not found (set COOP_WAW_ROOT); API-only mode");
        api.layer(CorsLayer::permissive())
    };

    tracing::info!("coop auth hub on http://{}", args.addr);
    axum::serve(tokio::net::TcpListener::bind(args.addr).await?, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, HeaderValue, StatusCode};
    use axum::response::IntoResponse;
    use axum::Json;
    use coop_a2a::agent_backend::AgentRegistry;
    use coop_a2a::connect::ConnectRequest;
    use coop_domain::Fleet;
    use coop_identity::{ApiKeyDirectory, IdentityAuth, MtlsDirectory};

    fn state() -> AppState {
        let auth = Arc::new(IdentityAuth::new(
            ApiKeyDirectory::demo(),
            None,
            Some(MtlsDirectory::demo()),
        ));
        let fleets = Arc::new(RwLock::new(vec![]));
        AppState {
            public_url: "http://127.0.0.1:7090".into(),
            hub: HubService::new(auth.clone(), AgentRegistry::default(), fleets.clone()),
            auth,
            fleets,
            mcp: Arc::new(RwLock::new(vec![])),
            store: None,
            connect_lock: Arc::new(tokio::sync::Mutex::new(())),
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
    async fn identity_provision_requires_redis_and_admin() {
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let mut op = HeaderMap::new();
        op.insert("x-api-key", HeaderValue::from_static("agent-a-demo-key"));
        let resp = create_principal(
            State(state()),
            op,
            Json(coop_a2a::http::identity::CreatePrincipalBody {
                agent_id: "x".into(),
                tenant_id: "t".into(),
                roles: vec![coop_domain::Role::Operator],
                fleet_ids: vec![],
                status: None,
            }),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        let mut admin = HeaderMap::new();
        admin.insert("x-api-key", HeaderValue::from_static("admin-demo-key"));
        let resp = create_principal(
            State(state()),
            admin,
            Json(coop_a2a::http::identity::CreatePrincipalBody {
                agent_id: "x".into(),
                tenant_id: "t".into(),
                roles: vec![coop_domain::Role::Operator],
                fleet_ids: vec![],
                status: None,
            }),
        )
        .await
        .into_response();
        // Admin ok AuthZ but no Redis store → 503
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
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

    #[tokio::test]
    async fn connect_rejects_operator_shared_secret() {
        // Operator lacks agent:register permission (assurance is independent of roles).
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("agent-a-demo-key"));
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

    #[tokio::test]
    async fn connect_updates_runtime_fleet() {
        // Local/demo: SharedSecret Service may satisfy High min assurance.
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(
                listener,
                Router::new().route("/health", get(|| async { "ok" })),
            )
            .await
            .unwrap();
        });
        let state = state();
        let mut headers = HeaderMap::new();
        // Service role + fleet scope + (dev) assurance relax for agent:register.
        headers.insert("x-api-key", HeaderValue::from_static("gateway-service-key"));
        let response = connect_agent(
            State(state.clone()),
            headers.clone(),
            Json(ConnectRequest {
                id: Some("example".into()),
                base_url: format!("http://{addr}"),
                auth_secret: "test".into(),
                kind: None,
                skills: None,
                fleet_id: Some("procurement".into()),
                for_agent: None,
            }),
        )
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(state.hub.agents().ids().contains(&"example".to_string()));
        let response = get_fleet(
            State(state),
            headers,
            axum::extract::Path("procurement".into()),
        )
        .await
        .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let fleet: Fleet = serde_json::from_slice(&body).unwrap();
        assert!(fleet.get("example").is_some());
        server.abort();
    }

    fn bearer(key: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            axum::http::header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {key}")).unwrap(),
        );
        h
    }

    fn with_if_match(mut h: HeaderMap, rev: u64) -> HeaderMap {
        h.insert(
            axum::http::header::IF_MATCH,
            HeaderValue::from_str(&format!("\"{rev}\"")).unwrap(),
        );
        h
    }

    async fn json_of(resp: axum::response::Response) -> (StatusCode, serde_json::Value) {
        let status = resp.status();
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn fleet_lifecycle_create_member_patch() {
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let s = state();

        let (st, _) = json_of(
            create_fleet(
                State(s.clone()),
                bearer("reader-demo-key"),
                Json(coop_a2a::http::CreateFleetBody {
                    id: "procurement".into(),
                    name: Some("ProcureIQ".into()),
                    members: vec![],
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, body) = json_of(
            create_fleet(
                State(s.clone()),
                bearer("gateway-service-key"),
                Json(coop_a2a::http::CreateFleetBody {
                    id: "procurement".into(),
                    name: Some("ProcureIQ".into()),
                    members: vec![],
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(body["revision"], 1);
        assert!(body["agents"].as_array().unwrap().is_empty());

        let (st, _) = json_of(
            create_fleet(
                State(s.clone()),
                bearer("gateway-service-key"),
                Json(coop_a2a::http::CreateFleetBody {
                    id: "procurement".into(),
                    name: None,
                    members: vec![],
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);

        let (st, _) = json_of(
            put_fleet_member(
                State(s.clone()),
                bearer("gateway-service-key"),
                axum::extract::Path(("procurement".into(), "agents-http".into())),
                None,
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::PRECONDITION_REQUIRED);

        let (st, body) = json_of(
            put_fleet_member(
                State(s.clone()),
                with_if_match(bearer("gateway-service-key"), 1),
                axum::extract::Path(("procurement".into(), "agents-http".into())),
                None,
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["revision"], 2);
        assert_eq!(body["agents"][0]["status"], "active");

        let (st, body) = json_of(
            delete_fleet_member(
                State(s.clone()),
                with_if_match(bearer("gateway-service-key"), 2),
                axum::extract::Path(("procurement".into(), "agents-http".into())),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["revision"], 3);
        assert_eq!(body["agents"][0]["status"], "suspended");

        let (st, body) = json_of(
            patch_fleet(
                State(s.clone()),
                with_if_match(bearer("gateway-service-key"), 3),
                axum::extract::Path("procurement".into()),
                Json(coop_a2a::http::PatchFleetBody {
                    name: Some("ProcureIQ Pilot".into()),
                    status: Some("suspended".into()),
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["name"], "ProcureIQ Pilot");
        assert_eq!(body["status"], "suspended");
        assert_eq!(body["revision"], 4);

        let (st, got) = json_of(
            get_fleet(
                State(s),
                bearer("gateway-service-key"),
                axum::extract::Path("procurement".into()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(got["status"], "suspended");
    }

    #[tokio::test]
    async fn fleet_create_rejects_invalid_id() {
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let (st, body) = json_of(
            create_fleet(
                State(state()),
                bearer("gateway-service-key"),
                Json(coop_a2a::http::CreateFleetBody {
                    id: "Bad_ID".into(),
                    name: None,
                    members: vec![],
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert!(body["error"].as_str().unwrap().contains("fleet id"));
    }
}
