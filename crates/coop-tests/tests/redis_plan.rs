//! PLAN_REDIS schema-2 integration — skips when Redis URL unset.

use coop_domain::{Fleet, FleetAgent, Principal, Role};
use coop_registry::mcp_config;
use coop_store::{bootstrap, keys, migrate_to_schema_2, StoredResult, StoredRun};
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
    let store = boot.store.expect("expected redis store");

    let report = migrate_to_schema_2(store.connectivity())
        .await
        .expect("migrate");
    let mut conn = store.connectivity().manager();
    let schema: Option<String> = conn.get(keys::schema_marker()).await.ok().flatten();
    assert!(
        report.schema_set || schema.as_deref() == Some(keys::SCHEMA_VERSION),
        "schema must be 2"
    );

    let fleet_id = format!("plan-fleet-{}", nanos());
    let agent_id = format!("plan-agent-{}", nanos());
    let mut fleet = Fleet::new(&fleet_id);
    fleet.upsert_member(FleetAgent::system(&agent_id));
    store.fleets().put_fleet(&fleet).await.expect("put fleet");

    let mcp = mcp_config(
        format!("plan-mcp-{}", nanos()),
        "https://mcp.exa.ai/mcp",
        "",
        vec!["web_search_exa".into()],
    );
    store
        .agents()
        .put_agent(&mcp, true)
        .await
        .expect("put mcp agent");
    let loaded_mcp = store
        .agents()
        .get_agent(&mcp.id)
        .await
        .expect("get mcp agent")
        .expect("mcp agent");
    assert_eq!(loaded_mcp.base_url, "https://mcp.exa.ai/mcp");

    let loaded = store
        .fleets()
        .get_fleet(&fleet_id)
        .await
        .expect("get")
        .expect("fleet exists");
    assert!(loaded.contains_active(&agent_id));
    assert_eq!(loaded.revision, fleet.revision);

    let edge = store
        .fleets()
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
    #[allow(deprecated)]
    let legacy_key = keys::fleet_members(&fleet_id);
    let legacy_exists: bool = conn.exists(legacy_key).await.unwrap_or(true);
    assert!(!legacy_exists, "legacy :members must be deleted on put");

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
        .auth()
        .put_principal(&principal, "active")
        .await
        .expect("put principal");
    let grants = store
        .auth()
        .list_fleet_grants(&principal_id)
        .await
        .expect("grants");
    assert!(grants.iter().any(|g| g == &fleet_id));
    let got = store
        .auth()
        .get_principal(&principal_id)
        .await
        .expect("get")
        .expect("principal");
    assert!(got.has_fleet_scope(&fleet_id));
    assert!(got.identity_revision >= 1);

    let task_id = format!("task-{}", nanos());
    store
        .results()
        .put(&StoredResult {
            task_id: task_id.clone(),
            fleet_id: Some(fleet_id.clone()),
            skill: Some("echo".into()),
            target_agent: Some(agent_id.clone()),
            principal_id: Some(principal_id.clone()),
            agent_id: Some(agent_id.clone()),
            status: "ok".into(),
            assurance: Some("low".into()),
            identity_revision: Some(got.identity_revision),
            fleet_revision: Some(loaded.revision),
            artifact_json: r#"{"ok":true}"#.into(),
            hops_json: None,
            created_at: 1,
        })
        .await
        .expect("put result");
    assert!(store
        .results()
        .get(&task_id)
        .await
        .expect("get result")
        .is_some());

    let wf = format!("proc:{}:contract:test", fleet_id);
    store
        .runs()
        .put(&StoredRun {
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
    assert!(store.runs().get(&wf).await.expect("get run").is_some());

    let stream_len: usize = redis::cmd("XLEN")
        .arg(keys::audit_events())
        .query_async(&mut conn)
        .await
        .unwrap_or(0);
    assert!(stream_len > 0, "audit stream should have events");
}
