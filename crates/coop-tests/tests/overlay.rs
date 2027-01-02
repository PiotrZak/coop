//! Overlay dispatch, G1 hop output, card marks, and write AuthZ.

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use coop_a2a::agent_backend::{AgentBackend, AgentRegistry};
use coop_a2a::http::{agent_card, put_graph, AppState};
use coop_a2a::hub::{AuthContext, HubService};
use coop_a2a::models::{JsonRpcRequest, JsonRpcResponse};
use coop_a2a::temporal_fleet::TemporalConfig;
use coop_domain::{AssuranceLevel, Fleet, FleetAgent, IdentityProof, Principal, Role};
use coop_graph::{
    CompiledCatalog, EdgeDef, GraphDef, NodeDef, OverlayBinding, OverlayMode, PortTarget, DONE,
};
use coop_identity::{ApiKeyDirectory, IdentityAuth};
use coop_registry::{AgentBackendConfig, AgentBackendKind, AuthStyle};
use serde_json::{json, Value};
use std::sync::{Arc, RwLock};
use tokio::sync::{Mutex, MutexGuard};

static OVERLAY_ENV: Mutex<()> = Mutex::const_new(());

async fn overlay_env() -> MutexGuard<'static, ()> {
    OVERLAY_ENV.lock().await
}

struct StubAgent {
    cfg: AgentBackendConfig,
}

impl StubAgent {
    fn stub(id: &str, skills: &[&str], priority: u32) -> Arc<dyn AgentBackend> {
        Arc::new(Self {
            cfg: AgentBackendConfig {
                id: id.into(),
                kind: AgentBackendKind::A2aPeer,
                base_url: format!("http://{id}.test"),
                auth_secret: "x".into(),
                auth_style: AuthStyle::Bearer,
                health_path: "/".into(),
                default_tenant_id: "t".into(),
                skills: skills.iter().map(|s| (*s).to_string()).collect(),
                priority,
                routes: vec![],
            },
        })
    }
}

#[async_trait::async_trait]
impl AgentBackend for StubAgent {
    fn config(&self) -> &AgentBackendConfig {
        &self.cfg
    }

    async fn ensure_ready(&self) -> anyhow::Result<()> {
        Ok(())
    }

    async fn dispatch_skill(
        &self,
        skill: &str,
        req: &JsonRpcRequest,
    ) -> anyhow::Result<JsonRpcResponse> {
        Ok(JsonRpcResponse::ok(
            req.id.clone(),
            json!({ "agent": self.cfg.id, "skill": skill, "native": true }),
        ))
    }
}

fn operator() -> Principal {
    Principal {
        agent_id: "operator".into(),
        tenant_id: "shared".into(),
        roles: vec![Role::Operator],
        fleet_ids: vec![],
        status: Default::default(),
        identity_revision: 0,
    }
}

fn auth() -> IdentityAuth {
    let mut keys = ApiKeyDirectory::new();
    keys.register("operator-demo-key", operator());
    IdentityAuth::new(keys, None, None)
}

fn fleets(agents: &[&str]) -> Vec<Fleet> {
    let mut members = vec![FleetAgent::system("operator")];
    members.extend(agents.iter().map(|id| FleetAgent::system(*id)));
    vec![Fleet {
        id: "procurement".into(),
        name: None,
        status: Default::default(),
        revision: 1,
        agents: members,
    }]
}

fn linear_assign(id: &str, set: Value) -> GraphDef {
    GraphDef {
        id: id.into(),
        entry: "mark".into(),
        max_steps: 4,
        nodes: vec![NodeDef {
            id: "mark".into(),
            kind: "assign".into(),
            port: None,
            set: set.as_object().cloned().unwrap_or_default(),
        }],
        edges: vec![EdgeDef {
            from: "mark".into(),
            to: DONE.into(),
            when: None,
        }],
    }
}

fn port_graph(id: &str, port: &str) -> GraphDef {
    GraphDef {
        id: id.into(),
        entry: "call".into(),
        max_steps: 8,
        nodes: vec![NodeDef {
            id: "call".into(),
            kind: "port".into(),
            port: Some(port.into()),
            set: Default::default(),
        }],
        edges: vec![EdgeDef {
            from: "call".into(),
            to: DONE.into(),
            when: None,
        }],
    }
}

fn catalog(graphs: Vec<GraphDef>, overlays: Vec<OverlayBinding>) -> CompiledCatalog {
    CompiledCatalog::compile_all(graphs, overlays).unwrap()
}

fn hub(
    agents: Vec<Arc<dyn AgentBackend>>,
    fleets: Vec<Fleet>,
    catalog: CompiledCatalog,
) -> HubService {
    HubService::new(
        Arc::new(auth()),
        AgentRegistry::new(agents),
        Arc::new(RwLock::new(fleets)),
    )
    .with_catalog(catalog)
}

fn send(skill: &str, target: &str) -> JsonRpcRequest {
    JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: "1".into(),
        method: "message/send".into(),
        params: json!({
            "skill": skill,
            "target_agent": target,
            "message": { "role": "user", "parts": [{ "kind": "data", "data": { "tenant_id": "shared" } }] },
        }),
    }
}

fn op_auth() -> AuthContext {
    AuthContext {
        principal: operator(),
        trust: AssuranceLevel::Low,
        proof: IdentityProof::SharedSecret,
    }
}

async fn dispatch(hub: &HubService, skill: &str, target: &str) -> Result<JsonRpcResponse, String> {
    hub.dispatch_authorized(&op_auth(), skill, Some(target), send(skill, target))
        .await
        .map_err(|e| e.to_string())
}

#[tokio::test]
async fn fill_forwards_when_native_skill_exists() {
    let _env = overlay_env().await;
    let overlay = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.fill".into(),
        mode: OverlayMode::Fill,
        ports: Default::default(),
    };
    let hub = hub(
        vec![StubAgent::stub("agents-http", &["task.execute"], 1)],
        fleets(&["agents-http"]),
        catalog(
            vec![linear_assign("g.fill", json!({"overlaid": true}))],
            vec![overlay],
        ),
    );
    let resp = dispatch(&hub, "task.execute", "agents-http").await.unwrap();
    assert_eq!(resp.result.unwrap()["native"], json!(true));
}

#[tokio::test]
async fn fill_runs_when_native_skill_is_missing() {
    let _env = overlay_env().await;
    let overlay = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.fill".into(),
        mode: OverlayMode::Fill,
        ports: Default::default(),
    };
    let hub = hub(
        vec![StubAgent::stub("agents-http", &["task.read"], 1)],
        fleets(&["agents-http"]),
        catalog(
            vec![linear_assign("g.fill", json!({"overlaid": true}))],
            vec![overlay],
        ),
    );
    let resp = dispatch(&hub, "task.execute", "agents-http").await.unwrap();
    assert_eq!(
        resp.result.unwrap()["artifact"]["data"]["overlaid"],
        json!(true)
    );
}

#[tokio::test]
async fn override_runs_even_when_native_skill_exists() {
    let _env = overlay_env().await;
    let overlay = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.over".into(),
        mode: OverlayMode::Override,
        ports: Default::default(),
    };
    let hub = hub(
        vec![StubAgent::stub("agents-http", &["task.execute"], 1)],
        fleets(&["agents-http"]),
        catalog(
            vec![linear_assign("g.over", json!({"overlaid": true}))],
            vec![overlay],
        ),
    );
    let resp = dispatch(&hub, "task.execute", "agents-http").await.unwrap();
    assert_eq!(
        resp.result.unwrap()["artifact"]["data"]["overlaid"],
        json!(true)
    );
}

#[tokio::test]
async fn missing_skill_and_overlay_rejects() {
    let _env = overlay_env().await;
    let hub = hub(
        vec![StubAgent::stub("agents-http", &["task.read"], 1)],
        fleets(&["agents-http"]),
        CompiledCatalog::new(),
    );
    let err = dispatch(&hub, "task.execute", "agents-http")
        .await
        .unwrap_err();
    assert!(err.contains("does not support"), "{err}");
}

#[tokio::test]
async fn overlay_port_recursion_is_blocked() {
    let _env = overlay_env().await;
    let graph = port_graph("g.loop", "again");
    let mut binding = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.loop".into(),
        mode: OverlayMode::Override,
        ports: Default::default(),
    };
    binding.ports.insert(
        "again".into(),
        PortTarget {
            agent: "agents-http".into(),
            skill: "task.execute".into(),
            bypass_overlay: false,
        },
    );
    let hub = hub(
        vec![StubAgent::stub("agents-http", &["task.execute"], 1)],
        fleets(&["agents-http"]),
        catalog(vec![graph], vec![binding]),
    );
    let err = dispatch(&hub, "task.execute", "agents-http")
        .await
        .unwrap_err();
    assert!(err.contains("re-entered"), "{err}");
}

#[tokio::test]
async fn bypass_port_does_not_reenter_overlay() {
    let _env = overlay_env().await;
    let graph = port_graph("g.bypass", "native_draft");
    let mut binding = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.bypass".into(),
        mode: OverlayMode::Override,
        ports: Default::default(),
    };
    binding.ports.insert(
        "native_draft".into(),
        PortTarget {
            agent: "agents-http".into(),
            skill: "task.execute".into(),
            bypass_overlay: true,
        },
    );
    let hub = hub(
        vec![StubAgent::stub("agents-http", &["task.execute"], 1)],
        fleets(&["agents-http"]),
        catalog(vec![graph], vec![binding]),
    );
    let resp = dispatch(&hub, "task.execute", "agents-http").await.unwrap();
    let data = &resp.result.unwrap()["artifact"]["data"];
    assert_eq!(data["native_draft"]["native"], json!(true));
}

#[tokio::test]
async fn nested_port_rejects_tenant_mismatch() {
    let _env = overlay_env().await;
    let graph = GraphDef {
        id: "g.tenant".into(),
        entry: "swap".into(),
        max_steps: 8,
        nodes: vec![
            NodeDef {
                id: "swap".into(),
                kind: "assign".into(),
                port: None,
                set: json!({"tenant_id": "other", "tenantId": "other"})
                    .as_object()
                    .cloned()
                    .unwrap(),
            },
            NodeDef {
                id: "call".into(),
                kind: "port".into(),
                port: Some("native".into()),
                set: Default::default(),
            },
        ],
        edges: vec![
            EdgeDef {
                from: "swap".into(),
                to: "call".into(),
                when: None,
            },
            EdgeDef {
                from: "call".into(),
                to: DONE.into(),
                when: None,
            },
        ],
    };
    let mut binding = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.tenant".into(),
        mode: OverlayMode::Override,
        ports: Default::default(),
    };
    binding.ports.insert(
        "native".into(),
        PortTarget {
            agent: "agents-http".into(),
            skill: "task.execute".into(),
            bypass_overlay: true,
        },
    );
    let hub = hub(
        vec![StubAgent::stub("agents-http", &["task.execute"], 1)],
        fleets(&["agents-http"]),
        catalog(vec![graph], vec![binding]),
    );
    let auth = AuthContext {
        principal: Principal {
            agent_id: "operator".into(),
            tenant_id: "acme".into(),
            roles: vec![Role::Operator],
            fleet_ids: vec![],
            status: Default::default(),
            identity_revision: 0,
        },
        trust: AssuranceLevel::Low,
        proof: IdentityProof::SharedSecret,
    };
    let req = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: "1".into(),
        method: "message/send".into(),
        params: json!({
            "skill": "task.execute",
            "target_agent": "agents-http",
            "message": { "role": "user", "parts": [{ "kind": "data", "data": { "tenant_id": "acme" } }] },
        }),
    };
    let err = hub
        .dispatch_authorized(&auth, "task.execute", Some("agents-http"), req)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("tenant mismatch"), "{err}");
}

#[tokio::test]
async fn nested_port_rejects_cross_fleet_target() {
    let _env = overlay_env().await;
    let graph = port_graph("g.cross", "other");
    let mut binding = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.cross".into(),
        mode: OverlayMode::Override,
        ports: Default::default(),
    };
    binding.ports.insert(
        "other".into(),
        PortTarget {
            agent: "mas".into(),
            skill: "task.execute".into(),
            bypass_overlay: true,
        },
    );
    let mut procurement = fleets(&["agents-http"]);
    procurement.push(Fleet {
        id: "other".into(),
        name: None,
        status: Default::default(),
        revision: 1,
        agents: vec![FleetAgent::system("operator"), FleetAgent::system("mas")],
    });
    let hub = hub(
        vec![
            StubAgent::stub("agents-http", &["task.execute"], 1),
            StubAgent::stub("mas", &["task.execute"], 2),
        ],
        procurement,
        catalog(vec![graph], vec![binding]),
    );
    let err = dispatch(&hub, "task.execute", "agents-http")
        .await
        .unwrap_err();
    assert!(err.contains("same fleet"), "{err}");
}

#[tokio::test]
async fn overlay_write_without_register_is_denied() {
    let _env = overlay_env().await;
    let auth = Arc::new(auth());
    let fleets = Arc::new(RwLock::new(vec![]));
    let state = AppState {
        public_url: "http://127.0.0.1:7090".into(),
        hub: HubService::new(auth.clone(), AgentRegistry::default(), fleets),
        auth,
        mcp: Arc::new(RwLock::new(vec![])),
        store: None,
        connect_lock: Arc::new(tokio::sync::Mutex::new(())),
        temporal: TemporalConfig::from_env(),
    };
    let mut headers = HeaderMap::new();
    headers.insert("x-api-key", HeaderValue::from_static("operator-demo-key"));
    let body = linear_assign("g1", json!({"ok": true}));
    let res = put_graph(
        State(state),
        axum::extract::Path("g1".into()),
        headers,
        Json(body),
    )
    .await
    .into_response();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn agent_card_marks_overlay_skills() {
    let _env = overlay_env().await;
    let overlay = OverlayBinding {
        agent: "agents-http".into(),
        skill: "contract.consult".into(),
        graph: "g.fill".into(),
        mode: OverlayMode::Fill,
        ports: Default::default(),
    };
    let auth = Arc::new(auth());
    let agents = AgentRegistry::new(vec![StubAgent::stub("agents-http", &["task.read"], 1)]);
    let state = AppState {
        public_url: "http://127.0.0.1:7090".into(),
        hub: HubService::new(
            auth.clone(),
            agents,
            Arc::new(RwLock::new(fleets(&["agents-http"]))),
        )
        .with_catalog(catalog(
            vec![linear_assign("g.fill", json!({"ok": true}))],
            vec![overlay],
        )),
        auth,
        mcp: Arc::new(RwLock::new(vec![])),
        store: None,
        connect_lock: Arc::new(tokio::sync::Mutex::new(())),
        temporal: TemporalConfig::from_env(),
    };
    let card = agent_card(State(state)).await.into_response();
    let body = axum::body::to_bytes(card.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    let skill = json["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "contract.consult")
        .expect("overlay skill on card");
    assert_eq!(skill["overlay"], json!(true));
    assert!(skill["description"].as_str().unwrap().contains("overlay"));
}

#[tokio::test]
async fn agent_card_keeps_native_skill_when_other_agent_has_fill_overlay() {
    let _env = overlay_env().await;
    let overlay = OverlayBinding {
        agent: "agents-http".into(),
        skill: "task.execute".into(),
        graph: "g.fill".into(),
        mode: OverlayMode::Fill,
        ports: Default::default(),
    };
    let auth = Arc::new(auth());
    let agents = AgentRegistry::new(vec![
        StubAgent::stub("mas", &["task.execute"], 1),
        StubAgent::stub("agents-http", &["task.read"], 2),
    ]);
    let state = AppState {
        public_url: "http://127.0.0.1:7090".into(),
        hub: HubService::new(
            auth.clone(),
            agents,
            Arc::new(RwLock::new(fleets(&["mas", "agents-http"]))),
        )
        .with_catalog(catalog(
            vec![linear_assign("g.fill", json!({"ok": true}))],
            vec![overlay],
        )),
        auth,
        mcp: Arc::new(RwLock::new(vec![])),
        store: None,
        connect_lock: Arc::new(tokio::sync::Mutex::new(())),
        temporal: TemporalConfig::from_env(),
    };
    let card = agent_card(State(state)).await.into_response();
    let body = axum::body::to_bytes(card.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    let skill = json["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "task.execute")
        .expect("native skill on card");
    assert_ne!(skill["overlay"], json!(true));
    assert_eq!(skill["description"], json!("via agent `mas`"));
}

struct TemplateAgent {
    cfg: AgentBackendConfig,
}

impl TemplateAgent {
    fn agents_http() -> Arc<dyn AgentBackend> {
        Arc::new(Self {
            cfg: AgentBackendConfig {
                id: "agents-http".into(),
                kind: AgentBackendKind::A2aPeer,
                base_url: "http://agents-http.test".into(),
                auth_secret: "x".into(),
                auth_style: AuthStyle::Bearer,
                health_path: "/".into(),
                default_tenant_id: "t".into(),
                skills: vec![
                    "contract.request".into(),
                    "contract.draft".into(),
                    "contract.dpa".into(),
                    "contract.read".into(),
                ],
                priority: 1,
                routes: vec![],
            },
        })
    }
}

#[async_trait::async_trait]
impl AgentBackend for TemplateAgent {
    fn config(&self) -> &AgentBackendConfig {
        &self.cfg
    }

    async fn ensure_ready(&self) -> anyhow::Result<()> {
        Ok(())
    }

    async fn dispatch_skill(
        &self,
        skill: &str,
        req: &JsonRpcRequest,
    ) -> anyhow::Result<JsonRpcResponse> {
        let data = req
            .params
            .pointer("/message/parts/0/data")
            .cloned()
            .unwrap_or(json!({}));
        Ok(JsonRpcResponse::ok(
            req.id.clone(),
            json!({
                "skill": skill,
                "status": "completed",
                "artifact": {
                    "name": format!("agents_http_{skill}"),
                    "mime_type": "application/json",
                    "data": {
                        "skill": skill,
                        "native": true,
                        "contractId": data.get("contractId").cloned().unwrap_or(json!(null)),
                        "draftBody": format!("template for {skill}"),
                        "clauses": { "scope": "pilot" },
                        "volumeBand": data.get("volumeBand").cloned().unwrap_or(json!("medium")),
                    }
                }
            }),
        ))
    }
}

fn g1_hub() -> HubService {
    hub(
        vec![TemplateAgent::agents_http()],
        fleets(&["agents-http"]),
        catalog(
            vec![coop_graph::g1::graph()],
            vec![
                coop_graph::g1::draft_binding(),
                coop_graph::g1::dpa_binding(),
            ],
        ),
    )
}

fn send_g1(skill: &str, contract_id: Option<&str>) -> JsonRpcRequest {
    let mut data = json!({
        "tenant_id": "shared",
        "tenantId": "shared",
        "recordCount": 50000,
        "dataCategories": ["commercial"],
    });
    if let Some(id) = contract_id {
        data["contractId"] = json!(id);
    }
    JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: "1".into(),
        method: "message/send".into(),
        params: json!({
            "skill": skill,
            "target_agent": "agents-http",
            "message": { "role": "user", "parts": [{ "kind": "data", "data": data }] },
        }),
    }
}

async fn dispatch_g1(
    hub: &HubService,
    skill: &str,
    contract_id: Option<&str>,
) -> Result<JsonRpcResponse, String> {
    hub.dispatch_authorized(
        &op_auth(),
        skill,
        Some("agents-http"),
        send_g1(skill, contract_id),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tokio::test]
async fn g1_draft_returns_template_fields_and_sections() {
    let _env = overlay_env().await;
    let resp = dispatch_g1(&g1_hub(), "contract.draft", Some("ctr-1"))
        .await
        .unwrap();
    let result = resp.result.unwrap();
    assert_eq!(result["artifact"]["name"], json!("overlay_contract.draft"));
    let data = &result["artifact"]["data"];
    assert_eq!(data["contractId"], json!("ctr-1"));
    assert_eq!(data["draftBody"], json!("template for contract.draft"));
    assert_eq!(data["draft"]["sections"][0]["id"], json!("body"));
    assert_eq!(data["native_draft"]["native"], json!(true));
    assert_eq!(data["native_draft"]["skill"], json!("contract.draft"));
}

#[tokio::test]
async fn g1_native_port_does_not_reenter_overlay() {
    let _env = overlay_env().await;
    let resp = dispatch_g1(&g1_hub(), "contract.dpa", Some("ctr-1"))
        .await
        .unwrap();
    let data = &resp.result.unwrap()["artifact"]["data"];
    assert_eq!(data["native_draft"]["skill"], json!("contract.dpa"));
    assert_eq!(data["native_draft"]["native"], json!(true));
}

#[tokio::test]
async fn g1_requires_contract_id() {
    let _env = overlay_env().await;
    let err = dispatch_g1(&g1_hub(), "contract.draft", None)
        .await
        .unwrap_err();
    assert!(err.contains("contractId"), "{err}");
}

#[tokio::test]
async fn contract_request_stays_native_under_g1() {
    let _env = overlay_env().await;
    let resp = dispatch_g1(&g1_hub(), "contract.request", Some("ctr-1"))
        .await
        .unwrap();
    let result = resp.result.unwrap();
    assert_eq!(result["artifact"]["data"]["native"], json!(true));
    assert_eq!(
        result["artifact"]["name"],
        json!("agents_http_contract.request")
    );
}

#[tokio::test]
async fn runner_off_falls_back_to_native_draft() {
    let _env = overlay_env().await;
    struct RestoreGraph;
    impl Drop for RestoreGraph {
        fn drop(&mut self) {
            std::env::remove_var("COOP_GRAPH");
        }
    }
    std::env::set_var("COOP_GRAPH", "0");
    let _restore = RestoreGraph;
    let result = dispatch_g1(&g1_hub(), "contract.draft", Some("ctr-1"))
        .await
        .unwrap()
        .result
        .unwrap();
    assert_eq!(result["artifact"]["data"]["native"], json!(true));
    assert_eq!(
        result["artifact"]["name"],
        json!("agents_http_contract.draft")
    );
    assert!(result["artifact"]["data"].get("draft").is_none());
}
