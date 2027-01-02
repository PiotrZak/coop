//! PLAN_REDIS schema-2 integration — skips when Redis URL unset.

use coop_domain::{Fleet, FleetAgent, Principal, Role};
use coop_registry::{AgentBackendConfig, AgentBackendKind};
use coop_store::{bootstrap, keys, StoredResult, StoredRun};
use redis::AsyncCommands;

fn redis_url() -> Option<String> {
    std::env::var("COOP_REDIS_URL")
        .or_else(|_| std::env::var("REDIS_URL"))
        .ok()
        .filter(|u| !u.trim().is_empty())
}

fn nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

#[tokio::test]
async fn fleet_edges_grants_results_runs_schema() {
    let Some(url) = redis_url() else {
        eprintln!("skip fleet_edges_grants_results_runs_schema — no COOP_REDIS_URL/REDIS_URL");
        return;
    };
    std::env::set_var("COOP_REDIS_URL", &url);
    std::env::remove_var("COOP_REQUIRE_REDIS");

    let boot = bootstrap().await.expect("bootstrap redis");
    let store = boot.store;

    let mut conn = store.connectivity().manager();

    let fleet_id = format!("plan-fleet-{}", nanos());
    let agent_id = format!("plan-agent-{}", nanos());
    let mut fleet = Fleet::new(&fleet_id);
    fleet.upsert_member(FleetAgent::system(&agent_id));
    store.put_fleet(&fleet).await.expect("put fleet");

    let mcp = AgentBackendConfig::new(
        AgentBackendKind::Mcp,
        Some(format!("plan-mcp-{}", nanos())),
        "https://mcp.exa.ai/mcp",
        "",
    )
    .with_skills(vec!["web_search_exa".into()]);
    store.put_agent(&mcp, true).await.expect("put mcp agent");
    let loaded_mcp = store
        .get_agent(&mcp.id)
        .await
        .expect("get mcp agent")
        .expect("mcp agent");
    assert_eq!(loaded_mcp.base_url, "https://mcp.exa.ai/mcp");

    let loaded = store
        .get_fleet(&fleet_id)
        .await
        .expect("get")
        .expect("fleet exists");
    assert!(loaded.contains_active(&agent_id));
    assert_eq!(loaded.revision, fleet.revision);

    let edge = store
        .get_member(&fleet_id, &agent_id)
        .await
        .expect("member")
        .expect("edge");
    assert!(edge.is_active());

    let reverse: Vec<String> = conn
        .smembers(keys::index_agent_fleets(&agent_id))
        .await
        .expect("reverse");
    assert!(reverse.iter().any(|id| id == &fleet_id));

    let principal_id = format!("plan-svc-{}", nanos());
    let principal = Principal {
        agent_id: principal_id.clone(),
        tenant_id: "shared".into(),
        roles: vec![Role::Service],
        fleet_ids: vec![fleet_id.clone()],
        status: Default::default(),
        identity_revision: 1,
    };
    store
        .put_principal(&principal, "active")
        .await
        .expect("put principal");
    let grants = store
        .list_fleet_grants(&principal_id)
        .await
        .expect("grants");
    assert!(grants.iter().any(|g| g == &fleet_id));
    let got = store
        .get_principal(&principal_id)
        .await
        .expect("get")
        .expect("principal");
    assert!(got.has_fleet_scope(&fleet_id));
    assert!(got.identity_revision >= 1);

    let wf_result = format!("proc:{}:exa:test", fleet_id);
    let task_id = format!("task-{}", nanos());
    store
        .put_result(&StoredResult {
            task_id: task_id.clone(),
            workflow_id: Some(wf_result.clone()),
            fleet_id: Some(fleet_id.clone()),
            tenant_id: Some("acme".into()),
            skill: Some("echo".into()),
            target_agent: Some(agent_id.clone()),
            backend_kind: Some("Mcp".into()),
            principal_id: Some(principal_id.clone()),
            agent_id: Some(agent_id.clone()),
            status: "ok".into(),
            assurance: Some("low".into()),
            identity_revision: Some(got.identity_revision),
            fleet_revision: Some(loaded.revision),
            artifact_name: Some("echo".into()),
            mime_type: Some("application/json".into()),
            artifact_json: r#"{"ok":true}"#.into(),
            hops_json: None,
            created_at: 1,
        })
        .await
        .expect("put result");
    let steps = store
        .get_run_steps(&fleet_id, "acme", &wf_result)
        .await
        .expect("get run steps");
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].tenant_id.as_deref(), Some("acme"));
    assert_eq!(steps[0].artifact_name.as_deref(), Some("echo"));
    assert_eq!(steps[0].artifact_json, r#"{"ok":true}"#);

    let wf = format!("proc:{}:contract:test", fleet_id);
    store
        .put_run(&StoredRun {
            workflow_id: wf.clone(),
            fleet_id: fleet_id.clone(),
            status: "running".into(),
            initiated_by_principal: Some(principal_id),
            initiated_by_agent: Some(agent_id),
            authorization_revision: Some(loaded.revision),
            updated_at: 1,
        })
        .await
        .expect("put run");
    assert!(store.get_run(&wf).await.expect("get run").is_some());

    let stream_len: usize = redis::cmd("XLEN")
        .arg(keys::audit_events())
        .query_async(&mut conn)
        .await
        .unwrap_or(0);
    assert!(stream_len > 0, "audit stream should have events");
}

#[tokio::test]
async fn graph_and_overlay_round_trip_compiles() {
    let Some(url) = redis_url() else {
        eprintln!("skip graph_and_overlay_round_trip_compiles — no COOP_REDIS_URL/REDIS_URL");
        return;
    };
    std::env::set_var("COOP_REDIS_URL", &url);

    let boot = bootstrap().await.expect("bootstrap redis");
    let store = boot.store;
    let suffix = nanos();
    let graph_id = format!("g.plan.{suffix}");
    let agent = format!("plan-overlay-{suffix}");
    let skill = "contract.draft";

    let graph = coop_graph::GraphDef {
        id: graph_id.clone(),
        entry: "templates".into(),
        max_steps: 4,
        nodes: vec![coop_graph::NodeDef {
            id: "templates".into(),
            kind: "port".into(),
            port: Some("native_draft".into()),
            set: Default::default(),
        }],
        edges: vec![coop_graph::EdgeDef {
            from: "templates".into(),
            to: coop_graph::DONE.into(),
            when: None,
        }],
    };
    store.put_graph(&graph).await.expect("put graph");

    let overlay = coop_graph::OverlayBinding {
        agent: agent.clone(),
        skill: skill.into(),
        graph: graph_id.clone(),
        mode: coop_graph::OverlayMode::Override,
        ports: [(
            "native_draft".into(),
            coop_graph::PortTarget {
                agent: agent.clone(),
                skill: skill.into(),
                bypass_overlay: true,
            },
        )]
        .into_iter()
        .collect(),
    };
    store.put_overlay(&overlay).await.expect("put overlay");

    let loaded = store
        .get_overlay(&agent, skill)
        .await
        .expect("get overlay")
        .expect("overlay exists");
    assert_eq!(loaded.graph, graph_id);

    let catalog = store
        .load_compiled_catalog()
        .await
        .expect("compile catalog");
    assert!(catalog.graph(&graph_id).is_some());
    assert!(catalog.overlay(&agent, skill).is_some());

    store
        .delete_overlay(&agent, skill)
        .await
        .expect("delete overlay");
    store.delete_graph(&graph_id).await.expect("delete graph");
}
