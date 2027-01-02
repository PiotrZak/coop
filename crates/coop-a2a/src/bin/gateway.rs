//! Coop auth hub — thin HTTP router over Identity / Registry / Routing handlers.

use anyhow::Result;
use axum::extract::{MatchedPath, Request};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::Router;
use clap::Parser;
use coop_a2a::agent_backend::{connect_backends, mcp_bindings_from_registry};
use coop_a2a::http::{
    a2a_rpc, agent_card, connect_agent, create_fleet, create_principal, delete_fleet_member,
    delete_graph, delete_overlay, get_fleet, get_graph, get_principal, get_result, get_run, health,
    list_fleets, list_overlays, mint_api_credential, patch_fleet, patch_principal,
    put_fleet_member, put_graph, put_overlay, ready, revoke_api_credential, whoami, AppState,
};
use coop_a2a::hub::HubService;
use coop_a2a::observability::{observe_root_if, SpanAttrs};
use coop_a2a::temporal_fleet::{self, TemporalConfig};
use coop_store::bootstrap;
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tracing_subscriber::EnvFilter;

fn is_authorization_denial(status: StatusCode) -> bool {
    matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
}

async fn trace_authorization_denials(request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
        .unwrap_or("unmatched");
    let attrs = SpanAttrs {
        metadata: json!({
            "http.method": request.method().as_str(),
            "http.route": route,
        }),
        tags: vec!["authorization".into()],
        ..Default::default()
    };
    observe_root_if(
        "http.authorization_denied",
        attrs,
        |sink| async move {
            let response = next.run(request).await;
            let status = response.status();
            let denied = is_authorization_denial(status);
            if denied {
                sink.merge_metadata(json!({"http.status_code": status.as_u16()}));
                sink.set_error(format!("HTTP {status} authorization denied"));
                sink.set_output(json!({
                    "status": status.as_u16(),
                    "outcome": "denied",
                }));
            }
            (response, denied)
        },
        |(_, denied)| *denied,
    )
    .await
    .0
}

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
    for binding in &mut mcp {
        (binding.fleet_id, binding.for_agent) = boot.store.get_mcp_scope(&binding.id).await?;
    }
    let fleets = Arc::new(RwLock::new(boot.registry.fleets.clone()));
    let graphs = match boot.store.load_compiled_catalog().await {
        Ok(catalog) => catalog,
        Err(e) => {
            tracing::error!(
                error = %e,
                "overlay catalog failed to compile; override skills will use native routes"
            );
            coop_graph::CompiledCatalog::new()
        }
    };
    tracing::info!(
        graphs = graphs.graph_count(),
        overlays = graphs.overlay_count(),
        "compiled overlay catalog"
    );
    let hub = HubService::new(auth.clone(), agents, fleets.clone())
        .with_store(boot.store.clone())
        .with_catalog(graphs);
    let state = AppState {
        public_url: format!("http://{}", args.addr),
        hub,
        auth,
        mcp: Arc::new(RwLock::new(mcp)),
        store: Some(boot.store),
        connect_lock: Arc::new(tokio::sync::Mutex::new(())),
        temporal: TemporalConfig::from_env(),
    };

    let api = Router::new()
        .route("/.well-known/agent.json", get(agent_card))
        .route("/health", get(health))
        .route("/ready", get(ready))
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
        .route("/fleets/{id}/runs", post(temporal_fleet::fleet_start))
        .route(
            "/fleets/{id}/runs/{workflow_id}/signal",
            post(temporal_fleet::fleet_signal),
        )
        .route(
            "/fleets/{id}/runs/{workflow_id}",
            get(temporal_fleet::fleet_status),
        )
        .route("/agents/connect", post(connect_agent))
        .route(
            "/graphs/{id}",
            put(put_graph).get(get_graph).delete(delete_graph),
        )
        .route("/agents/{id}/overlays", get(list_overlays))
        .route(
            "/agents/{id}/overlays/{skill}",
            put(put_overlay).delete(delete_overlay),
        )
        .route("/a2a", post(a2a_rpc))
        .route("/results/{task_id}", get(get_result))
        .route("/runs/{workflow_id}", get(get_run))
        .with_state(state)
        .layer(middleware::from_fn(trace_authorization_denials));

    // WAW MVP: same origin serves portable network + browser runtime + hub API.
    let app = if let Some(root) = resolve_waw_root(args.waw_root.clone()) {
        tracing::info!(path = %root.display(), "serving WAW static publish");
        let index = root.join("index.html");
        api.route_service("/coop_hub", ServeFile::new(index.clone()))
            .fallback_service(ServeDir::new(root).append_index_html_on_directories(true))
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
    use axum::http::{HeaderMap, HeaderValue};
    use axum::response::IntoResponse;
    use axum::Json;
    use coop_a2a::agent_backend::AgentRegistry;
    use coop_a2a::connect::ConnectRequest;
    use coop_domain::Fleet;
    use coop_identity::{ApiKeyDirectory, IdentityAuth, MtlsDirectory};

    #[test]
    fn authorization_denial_tracing_only_selects_401_and_403() {
        assert!(is_authorization_denial(StatusCode::UNAUTHORIZED));
        assert!(is_authorization_denial(StatusCode::FORBIDDEN));
        assert!(!is_authorization_denial(StatusCode::BAD_REQUEST));
        assert!(!is_authorization_denial(StatusCode::INTERNAL_SERVER_ERROR));
    }
    fn test_auth() -> Arc<IdentityAuth> {
        use coop_domain::{Principal, Role};
        let mut keys = ApiKeyDirectory::new();
        let entry = |id: &str, role: Role, fleets: &[&str]| Principal {
            agent_id: id.into(),
            tenant_id: "shared".into(),
            roles: vec![role],
            fleet_ids: fleets.iter().map(|s| (*s).into()).collect(),
            status: Default::default(),
            identity_revision: 0,
        };
        keys.register("operator-demo-key", entry("operator", Role::Operator, &[]));
        keys.register("reader-demo-key", entry("reader", Role::Reader, &[]));
        keys.register(
            "gateway-service-key",
            entry("coop-gateway", Role::Service, &["procurement"]),
        );
        keys.register("admin-demo-key", entry("coop-admin", Role::Admin, &[]));
        let mut mtls = MtlsDirectory::new();
        mtls.register(
            "operator.agents.local",
            entry("operator", Role::Operator, &[]),
        );
        Arc::new(IdentityAuth::new(keys, None, Some(mtls)))
    }

    fn state() -> AppState {
        // In-memory hub (no Redis store). A shell/.env with COOP_REQUIRE_REDIS=1 would make
        // fleet AuthZ fail closed with 503; keep these unit/smoke tests hermetic.
        std::env::remove_var("COOP_REQUIRE_REDIS");
        let auth = test_auth();
        let fleets = Arc::new(RwLock::new(vec![]));
        AppState {
            public_url: "http://127.0.0.1:7090".into(),
            hub: HubService::new(auth.clone(), AgentRegistry::default(), fleets.clone()),
            auth,
            mcp: Arc::new(RwLock::new(vec![])),
            store: None,
            connect_lock: Arc::new(tokio::sync::Mutex::new(())),
            temporal: TemporalConfig::from_env(),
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
        op.insert("x-api-key", HeaderValue::from_static("operator-demo-key"));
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
            auth_style: None,
            default_tenant_id: None,
            ..Default::default()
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
        headers.insert("x-api-key", HeaderValue::from_static("operator-demo-key"));
        let body = ConnectRequest {
            id: None,
            base_url: "http://127.0.0.1:9".into(),
            auth_secret: "x".into(),
            kind: None,
            skills: None,
            fleet_id: None,
            for_agent: None,
            auth_style: None,
            default_tenant_id: None,
            ..Default::default()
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
                auth_style: None,
                default_tenant_id: None,
                ..Default::default()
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

    /// Mock Streamable-HTTP MCP: `initialize` + `tools/call` on POST `/mcp` and `/mcp/`.
    async fn spawn_mock_mcp() -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mcp = axum::routing::post(|Json(body): Json<serde_json::Value>| async move {
            let method = body.get("method").and_then(|m| m.as_str()).unwrap_or("");
            let id = body.get("id").cloned().unwrap_or(serde_json::json!(1));
            let result = match method {
                "initialize" => serde_json::json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "serverInfo": { "name": "mock-mcp", "version": "0" }
                }),
                "tools/list" => serde_json::json!({
                    "tools": [
                        { "name": "oc_coverage", "inputSchema": { "type": "object", "properties": {} } },
                        { "name": "search_policy", "inputSchema": { "type": "object", "properties": { "query": { "type": "string" } } } },
                        { "name": "supplier_list", "inputSchema": { "type": "object", "properties": {} } },
                        { "name": "list_suppliers", "inputSchema": { "type": "object", "properties": {} } },
                        { "name": "web_search_exa", "inputSchema": { "type": "object", "properties": { "query": { "type": "string" }, "numResults": { "type": "integer" } }, "required": ["query"] }, "annotations": { "readOnlyHint": true } },
                        { "name": "web_fetch_exa", "inputSchema": { "type": "object", "properties": { "urls": { "type": "array" } } }, "annotations": { "readOnlyHint": true } }
                    ]
                }),
                "tools/call" => {
                    let name = body
                        .pointer("/params/name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown");
                    serde_json::json!({
                        "content": [{ "type": "text", "text": format!("ok:{name}") }]
                    })
                }
                _ => serde_json::json!({ "ok": true, "method": method }),
            };
            Json(serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }))
        });
        let app = Router::new().route("/mcp", mcp.clone()).route("/mcp/", mcp);
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}/mcp/"), server)
    }

    async fn smoke_mcp_connect_and_call(agent_id: &str, skill: &str, auth_style: Option<&str>) {
        smoke_mcp_connect_and_call_secret(agent_id, skill, auth_style, "anonymous", &[skill]).await;
    }

    async fn smoke_mcp_connect_and_call_secret(
        agent_id: &str,
        skill: &str,
        auth_style: Option<&str>,
        auth_secret: &str,
        skills: &[&str],
    ) {
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let (mcp_base, server) = spawn_mock_mcp().await;
        let s = state();
        let svc = bearer("gateway-service-key");

        // Implicit fleet create on connect (empty POST /fleets roster is fail-closed for join).
        let (st, body) = json_of(
            connect_agent(
                State(s.clone()),
                svc.clone(),
                Json(ConnectRequest {
                    id: Some(agent_id.into()),
                    base_url: mcp_base,
                    auth_secret: auth_secret.into(),
                    kind: Some("mcp".into()),
                    skills: Some(skills.iter().map(|s| (*s).to_string()).collect()),
                    fleet_id: Some("procurement".into()),
                    for_agent: None,
                    auth_style: auth_style.map(str::to_string),
                    default_tenant_id: None,
                    ..Default::default()
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "connect {agent_id}: {body}");
        assert_eq!(body["id"], agent_id);
        assert!(s.hub.agents().ids().contains(&agent_id.to_string()));

        let (st, fleet_body) = json_of(
            get_fleet(
                State(s.clone()),
                svc.clone(),
                axum::extract::Path("procurement".into()),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let fleet: Fleet = serde_json::from_value(fleet_body).unwrap();
        assert!(
            fleet.get(agent_id).is_some(),
            "{agent_id} missing from fleet roster"
        );

        let (st, a2a) = json_of(
            a2a_rpc(
                State(s),
                svc,
                Json(coop_a2a::models::JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: "smoke".into(),
                    method: "message/send".into(),
                    params: serde_json::json!({
                        "skill": skill,
                        "target_agent": agent_id,
                        "message": {
                            "role": "user",
                            "parts": [{ "kind": "data", "data": {} }]
                        }
                    }),
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "a2a {agent_id}/{skill}: {a2a}");
        assert!(a2a.get("error").is_none(), "a2a error: {a2a}");
        server.abort();
    }

    #[tokio::test]
    async fn smoke_mcp_pipeworx() {
        smoke_mcp_connect_and_call("pipeworx", "oc_coverage", Some("bearer")).await;
    }

    #[tokio::test]
    async fn smoke_mcp_enterprise_proc() {
        smoke_mcp_connect_and_call("mcp-enterprise-proc", "search_policy", Some("mcp_secret"))
            .await;
    }

    #[tokio::test]
    async fn smoke_mcp_zavora_proc() {
        smoke_mcp_connect_and_call("mcp-zavora-proc", "supplier_list", Some("bearer")).await;
    }

    #[tokio::test]
    async fn smoke_mcp_zavora_supplier() {
        smoke_mcp_connect_and_call("mcp-zavora-supplier", "list_suppliers", Some("bearer")).await;
    }

    #[tokio::test]
    async fn smoke_mcp_exa() {
        smoke_mcp_connect_and_call_secret(
            "exa",
            "web_search_exa",
            Some("bearer"),
            "",
            &["web_search_exa", "web_fetch_exa"],
        )
        .await;
    }

    #[tokio::test]
    async fn smoke_mcp_exa_bearer_key() {
        smoke_mcp_connect_and_call_secret(
            "exa",
            "web_fetch_exa",
            Some("bearer"),
            "test-exa-key",
            &["web_search_exa", "web_fetch_exa"],
        )
        .await;
    }

    #[tokio::test]
    async fn smoke_mcp_a2a_denies_non_member_target() {
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let (mcp_base, server) = spawn_mock_mcp().await;
        let s = state();
        let svc = bearer("gateway-service-key");

        let (st, _) = json_of(
            connect_agent(
                State(s.clone()),
                svc.clone(),
                Json(ConnectRequest {
                    id: Some("pipeworx".into()),
                    base_url: mcp_base,
                    auth_secret: "anonymous".into(),
                    kind: Some("mcp".into()),
                    skills: None,
                    fleet_id: Some("procurement".into()),
                    for_agent: None,
                    auth_style: Some("bearer".into()),
                    default_tenant_id: None,
                    ..Default::default()
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let (st, a2a) = json_of(
            a2a_rpc(
                State(s),
                svc,
                Json(coop_a2a::models::JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: "deny".into(),
                    method: "message/send".into(),
                    params: serde_json::json!({
                        "skill": "oc_coverage",
                        "target_agent": "not-on-roster",
                        "message": {
                            "role": "user",
                            "parts": [{ "kind": "data", "data": {} }]
                        }
                    }),
                }),
            )
            .await
            .into_response(),
        )
        .await;
        // Denied membership may surface as JSON-RPC error (200) or HTTP 4xx.
        assert!(
            a2a.get("error").is_some() || st.is_client_error(),
            "expected fleet deny for unknown target: status={st} body={a2a}"
        );
        server.abort();
    }

    /// Live Pipeworx Open Contracting — needs network. Run:
    /// `cargo test -p coop-a2a --bin coop-gateway live_mcp_pipeworx -- --ignored`
    #[tokio::test]
    #[ignore = "live Pipeworx HTTP; needs network"]
    async fn live_mcp_pipeworx() {
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let s = state();
        let svc = bearer("gateway-service-key");
        let secret = std::env::var("PIPEWORX_API_KEY").unwrap_or_else(|_| "anonymous".into());
        let base = std::env::var("MCP_OPEN_CONTRACTING_URL")
            .unwrap_or_else(|_| "https://gateway.pipeworx.io/open-contracting/mcp/".into());

        let (st, body) = json_of(
            connect_agent(
                State(s.clone()),
                svc.clone(),
                Json(ConnectRequest {
                    id: Some("pipeworx".into()),
                    base_url: base,
                    auth_secret: secret,
                    kind: Some("mcp".into()),
                    skills: None,
                    fleet_id: Some("procurement".into()),
                    for_agent: None,
                    auth_style: Some("bearer".into()),
                    default_tenant_id: None,
                    ..Default::default()
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "live connect: {body}");

        let (st, a2a) = json_of(
            a2a_rpc(
                State(s),
                svc,
                Json(coop_a2a::models::JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: "live".into(),
                    method: "message/send".into(),
                    params: serde_json::json!({
                        "skill": "oc_coverage",
                        "target_agent": "pipeworx",
                        "message": {
                            "role": "user",
                            "parts": [{ "kind": "data", "data": {} }]
                        }
                    }),
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "live a2a: {a2a}");
        assert!(a2a.get("error").is_none(), "live a2a error: {a2a}");
    }

    /// Live Exa MCP — needs network. Keyless search/fetch works; `EXA_API_KEY` is optional.
    /// `cargo test -p coop-a2a --bin coop-gateway live_mcp_exa -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "live Exa HTTP; needs network"]
    async fn live_mcp_exa() {
        std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
        let s = state();
        let svc = bearer("gateway-service-key");
        let secret = std::env::var("EXA_API_KEY").unwrap_or_default();
        let base = std::env::var("EXA_MCP_URL").unwrap_or_else(|_| "https://mcp.exa.ai/mcp".into());

        let (st, body) = json_of(
            connect_agent(
                State(s.clone()),
                svc.clone(),
                Json(ConnectRequest {
                    id: Some("exa".into()),
                    base_url: base,
                    auth_secret: secret,
                    kind: Some("mcp".into()),
                    skills: Some(vec!["web_search_exa".into(), "web_fetch_exa".into()]),
                    fleet_id: Some("procurement".into()),
                    for_agent: None,
                    auth_style: Some("bearer".into()),
                    default_tenant_id: None,
                    ..Default::default()
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "live exa connect: {body}");

        let (st, a2a) = json_of(
            a2a_rpc(
                State(s),
                svc,
                Json(coop_a2a::models::JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: "live-exa".into(),
                    method: "message/send".into(),
                    params: serde_json::json!({
                        "skill": "web_search_exa",
                        "target_agent": "exa",
                        "message": {
                            "role": "user",
                            "parts": [{ "kind": "data", "data": {
                                "query": "Exa MCP hosted server",
                                "numResults": 1
                            }}]
                        }
                    }),
                }),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "live exa a2a: {a2a}");
        assert!(a2a.get("error").is_none(), "live exa a2a error: {a2a}");
    }
}
