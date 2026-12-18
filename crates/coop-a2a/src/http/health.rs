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

    let fleets_n = s.app.fleets.read().map(|g| g.len()).unwrap_or(0);
    let agents_n = agents["items"].as_array().map(|a| a.len()).unwrap_or(0);
    let agents_ok = agents["ok"].as_bool() == Some(true);
    let redis_ok = redis["ok"].as_bool() == Some(true);
    let temporal_ok = temporal["ok"].as_bool() == Some(true);

    // Identity + Routing are in-process once the gateway is up.
    let identity = json!({ "ok": true, "auth": "loaded" });
    let routing = json!({ "ok": true, "hub": "loaded" });
    let registry = json!({
        "ok": redis_ok && agents_ok,
        "agents": agents_n,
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
        let id = backend.id().to_string();
        let kind = backend.config().kind;
        let base_url = backend.config().base_url.clone();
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
    async fn ready_memory_mode_fails_without_temporal() {
        let s = ready_state("127.0.0.1:1");
        let report = build_ready_report(&s).await;
        assert_eq!(report["dependencies"]["redis"]["mode"], "memory");
        assert_eq!(report["dependencies"]["redis"]["ok"], true);
        assert_eq!(report["dependencies"]["agents"]["connected"], 0);
        assert_eq!(report["dependencies"]["temporal"]["ok"], false);
        assert_eq!(report["ok"], false);
        assert_eq!(report["bounded_contexts"]["identity"]["ok"], true);
        assert_eq!(report["bounded_contexts"]["routing"]["ok"], true);
        assert_eq!(report["bounded_contexts"]["process"]["ok"], false);
    }
}
