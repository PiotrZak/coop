//! Liveness (`/health`) and readiness (`/ready`) — Redis, Temporal, outside agents, BCs.

use super::AppState;
use crate::temporal_fleet::TemporalFleetState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone)]
pub struct ReadyState {
    pub app: AppState,
    pub temporal: TemporalFleetState,
}

/// Cheap process liveness — used by Docker / Cloud Run probes.
pub async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "role": "auth_hub" }))
}

/// Deep readiness: Redis, Temporal, registered outside agents, and BC summary.
/// Returns 503 when any required dependency is down.
pub async fn ready(State(s): State<ReadyState>) -> impl IntoResponse {
    let report = build_ready_report(&s).await;
    let status = if report["ok"].as_bool() == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(report))
}

async fn build_ready_report(s: &ReadyState) -> Value {
    let redis = check_redis(&s.app).await;
    let temporal = check_temporal(&s.temporal).await;
    let agents = check_agents(&s.app).await;
    let connectors = connectors_from_agents(&agents);

    let fleets_n = s.app.fleets.read().map(|g| g.len()).unwrap_or(0);
    let agents_n = agents["items"].as_array().map(|a| a.len()).unwrap_or(0);
    let connectors_n = connectors["connected"].as_u64().unwrap_or(0);
    let agents_ok = agents["ok"].as_bool() == Some(true);
    let connectors_ok = connectors["ok"].as_bool() == Some(true);
    let redis_ok = redis["ok"].as_bool() == Some(true);
    let temporal_ok = temporal["ok"].as_bool() == Some(true);

    // Identity + Routing are in-process once the gateway is up.
    let identity = json!({ "ok": true, "auth": "loaded" });
    let routing = json!({ "ok": true, "hub": "loaded" });
    let registry = json!({
        "ok": redis_ok && agents_ok,
        "agents": agents_n,
        "connectors": connectors_n,
        "fleets": fleets_n,
        "store": if s.app.store.is_some() { "redis" } else { "memory" },
    });
    let process = json!({
        "ok": temporal_ok,
        "temporal": &temporal,
    });

    let ok = redis_ok
        && temporal_ok
        && agents_ok
        && connectors_ok
        && identity["ok"].as_bool() == Some(true)
        && registry["ok"].as_bool() == Some(true)
        && routing["ok"].as_bool() == Some(true)
        && process["ok"].as_bool() == Some(true);

    json!({
        "ok": ok,
        "role": "auth_hub",
        "bounded_contexts": {
            "identity": identity,
            "registry": registry,
            "routing": routing,
            "process": process,
        },
        "dependencies": {
            "redis": redis,
            "temporal": temporal,
            "agents": agents,
            "connectors": connectors,
        },
    })
}

async fn check_redis(app: &AppState) -> Value {
    match &app.store {
        Some(store) => match store.connectivity().ping().await {
            Ok(()) => json!({
                "ok": true,
                "mode": "redis",
                "endpoint": store.connectivity().endpoint,
            }),
            Err(e) => json!({
                "ok": false,
                "mode": "redis",
                "endpoint": store.connectivity().endpoint,
                "error": e.to_string(),
            }),
        },
        None => json!({
            "ok": true,
            "mode": "memory",
            "detail": "COOP_REDIS_URL unset; in-memory Identity/Registry",
        }),
    }
}

async fn check_temporal(temporal: &TemporalFleetState) -> Value {
    let address = temporal.temporal_address.clone();
    let namespace = temporal.temporal_namespace.clone();
    match tokio::time::timeout(Duration::from_secs(3), temporal.ping()).await {
        Ok(Ok(())) => json!({
            "ok": true,
            "address": address,
            "namespace": namespace,
        }),
        Ok(Err(e)) => json!({
            "ok": false,
            "address": address,
            "namespace": namespace,
            "error": e.to_string(),
        }),
        Err(_) => json!({
            "ok": false,
            "address": address,
            "namespace": namespace,
            "error": "timeout connecting to Temporal",
        }),
    }
}

async fn check_agents(app: &AppState) -> Value {
    let backends = app.hub.agents().list();
    if backends.is_empty() {
        return json!({
            "ok": true,
            "connected": 0,
            "items": [],
            "detail": "no outside agents connected yet (POST /agents/connect)",
        });
    }

    let mut items = Vec::with_capacity(backends.len());
    let mut all_ok = true;
    for backend in backends {
        let cfg = backend.config();
        let id = backend.id().to_string();
        let kind = cfg.kind;
        let base_url = cfg.base_url.clone();
        let skills = cfg.skills.clone();
        let result = tokio::time::timeout(Duration::from_secs(3), backend.ensure_ready()).await;
        let (ok, error) = match result {
            Ok(Ok(())) => (true, None),
            Ok(Err(e)) => (false, Some(e.to_string())),
            Err(_) => (false, Some("timeout".into())),
        };
        if !ok {
            all_ok = false;
        }
        let mut item = json!({
            "id": id,
            "kind": kind,
            "base_url": base_url,
            "skills": skills,
            "ok": ok,
        });
        if let Some(err) = error {
            item["error"] = json!(err);
        }
        items.push(item);
    }

    json!({
        "ok": all_ok,
        "connected": items.len(),
        "items": items,
    })
}

/// MCP system connectors (Pipeworx / bridged procurement MCPs, etc.) — subset of agents.
fn connectors_from_agents(agents: &Value) -> Value {
    let Some(all) = agents["items"].as_array() else {
        return json!({
            "ok": true,
            "connected": 0,
            "items": [],
            "detail": "no MCP connectors connected yet (POST /agents/connect kind=mcp)",
        });
    };
    let items: Vec<Value> = all
        .iter()
        .filter(|item| item["kind"] == "mcp")
        .cloned()
        .collect();
    if items.is_empty() {
        return json!({
            "ok": true,
            "connected": 0,
            "items": [],
            "detail": "no MCP connectors connected yet (POST /agents/connect kind=mcp)",
        });
    }
    let all_ok = items.iter().all(|i| i["ok"].as_bool() == Some(true));
    json!({
        "ok": all_ok,
        "connected": items.len(),
        "items": items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_backend::AgentRegistry;
    use crate::hub::HubService;
    use coop_domain::Fleet;
    use coop_identity::{ApiKeyDirectory, IdentityAuth, MtlsDirectory};
    use std::sync::{Arc, RwLock};

    fn ready_state(temporal_address: &str) -> ReadyState {
        let auth = Arc::new(IdentityAuth::new(
            ApiKeyDirectory::demo(),
            None,
            Some(MtlsDirectory::demo()),
        ));
        let fleets = Arc::new(RwLock::new(vec![Fleet::new("procurement")]));
        let hub = HubService::new(auth.clone(), AgentRegistry::default(), fleets.clone());
        let app = AppState {
            public_url: "http://127.0.0.1:7090".into(),
            hub: hub.clone(),
            auth: auth.clone(),
            fleets,
            mcp: Arc::new(RwLock::new(vec![])),
            store: None,
            connect_lock: Arc::new(tokio::sync::Mutex::new(())),
        };
        ReadyState {
            app,
            temporal: TemporalFleetState {
                auth,
                hub,
                temporal_address: temporal_address.into(),
                temporal_namespace: "default".into(),
                task_queue: "procurement".into(),
            },
        }
    }

    #[tokio::test]
    async fn ready_memory_mode_lists_empty_connectors() {
        // Temporal ping uses SDK env (`TEMPORAL_ADDRESS`), not ReadyState.address —
        // so overall `ok` may be true when a local Temporal is running.
        let s = ready_state("127.0.0.1:1");
        let report = build_ready_report(&s).await;
        assert_eq!(report["dependencies"]["redis"]["mode"], "memory");
        assert_eq!(report["dependencies"]["redis"]["ok"], true);
        assert_eq!(report["dependencies"]["agents"]["connected"], 0);
        assert_eq!(report["dependencies"]["connectors"]["connected"], 0);
        assert_eq!(report["dependencies"]["connectors"]["ok"], true);
        assert!(report["dependencies"]["connectors"]["items"]
            .as_array()
            .is_some_and(|a| a.is_empty()));
        assert_eq!(report["bounded_contexts"]["identity"]["ok"], true);
        assert_eq!(report["bounded_contexts"]["routing"]["ok"], true);
        assert_eq!(report["bounded_contexts"]["registry"]["connectors"], 0);
    }

    #[tokio::test]
    async fn ready_lists_mcp_connectors_separately() {
        use crate::adapters::mcp::McpClient;
        use coop_registry::{mcp_config, AuthStyle};
        use std::sync::Arc;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mock = tokio::spawn(async move {
            let app = axum::Router::new().route(
                "/mcp/",
                axum::routing::post(|Json(body): Json<Value>| async move {
                    let id = body.get("id").cloned().unwrap_or(json!(1));
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2024-11-05",
                            "capabilities": {},
                            "serverInfo": { "name": "mock", "version": "0" }
                        }
                    }))
                }),
            );
            axum::serve(listener, app).await.ok();
        });

        let auth = Arc::new(IdentityAuth::new(
            ApiKeyDirectory::demo(),
            None,
            Some(MtlsDirectory::demo()),
        ));
        let fleets = Arc::new(RwLock::new(vec![Fleet::new("procurement")]));
        let registry = AgentRegistry::default();
        let mut cfg = mcp_config(
            "mcp-open-contracting",
            format!("http://{addr}"),
            "anonymous",
            vec!["oc_coverage".into()],
        );
        cfg.auth_style = AuthStyle::Bearer;
        registry.upsert(Arc::new(McpClient::new(cfg)));
        let hub = HubService::new(auth.clone(), registry, fleets.clone());
        let app = AppState {
            public_url: "http://127.0.0.1:7090".into(),
            hub: hub.clone(),
            auth: auth.clone(),
            fleets,
            mcp: Arc::new(RwLock::new(vec![])),
            store: None,
            connect_lock: Arc::new(tokio::sync::Mutex::new(())),
        };
        let s = ReadyState {
            app,
            temporal: TemporalFleetState {
                auth,
                hub,
                temporal_address: "127.0.0.1:1".into(),
                temporal_namespace: "default".into(),
                task_queue: "procurement".into(),
            },
        };
        let report = build_ready_report(&s).await;
        assert_eq!(report["dependencies"]["connectors"]["connected"], 1);
        assert_eq!(
            report["dependencies"]["connectors"]["items"][0]["id"],
            "mcp-open-contracting"
        );
        assert_eq!(
            report["dependencies"]["connectors"]["items"][0]["kind"],
            "mcp"
        );
        assert_eq!(
            report["dependencies"]["connectors"]["items"][0]["skills"][0],
            "oc_coverage"
        );
        assert_eq!(report["bounded_contexts"]["registry"]["connectors"], 1);
        mock.abort();
    }
}
