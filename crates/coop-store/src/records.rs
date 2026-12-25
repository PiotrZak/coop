//! Execution & telemetry records — `coop:audit:events`, `coop:result:*`, `coop:run:*`.

use crate::keys;
use crate::store::CoopStore;
use anyhow::{Context, Result};
use redis::AsyncCommands;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Approximate stream trim (ops-tuned default from PLAN_REDIS).
const AUDIT_MAXLEN: usize = 100_000;

#[derive(Debug, Clone, Default)]
pub struct AuditEvent {
    pub actor_id: String,
    pub action: String,
    pub request_id: Option<String>,
    pub fleet_id: Option<String>,
    pub target_agent_id: Option<String>,
    pub prev_rev: Option<u64>,
    pub new_rev: Option<u64>,
    pub identity_revision: Option<u64>,
    pub denial_reason: Option<String>,
    pub payload_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredResult {
    pub task_id: String,
    pub fleet_id: Option<String>,
    pub skill: Option<String>,
    pub target_agent: Option<String>,
    pub principal_id: Option<String>,
    pub agent_id: Option<String>,
    pub status: String,
    pub assurance: Option<String>,
    pub identity_revision: Option<u64>,
    pub fleet_revision: Option<u64>,
    pub artifact_json: String,
    /// Compact hop table for `procurement.sequence` (id / target_agent / skill / status).
    pub hops_json: Option<String>,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredRun {
    pub workflow_id: String,
    pub fleet_id: String,
    pub status: String,
    pub initiated_by_principal: Option<String>,
    pub initiated_by_agent: Option<String>,
    pub authorization_revision: Option<u64>,
    pub updated_at: u64,
}

fn arg_opt<T: redis::ToRedisArgs>(cmd: &mut redis::Cmd, field: &str, val: Option<T>) {
    if let Some(v) = val {
        cmd.arg(field).arg(v);
    }
}

impl CoopStore {
    // ── Audit ──────────────────────────────────────────────────────────

    pub async fn append_audit(&self, event: &AuditEvent) -> Result<String> {
        let mut conn = self.manager();
        let event_id = Uuid::new_v4().to_string();
        let ts = crate::now_millis();
        let mut cmd = redis::cmd("XADD");
        cmd.arg(keys::audit_events())
            .arg("MAXLEN")
            .arg("~")
            .arg(AUDIT_MAXLEN)
            .arg("*")
            .arg("event_id")
            .arg(&event_id)
            .arg("ts")
            .arg(&ts)
            .arg("actor_id")
            .arg(&event.actor_id)
            .arg("action")
            .arg(&event.action);
        arg_opt(&mut cmd, "request_id", event.request_id.as_deref());
        arg_opt(&mut cmd, "fleet_id", event.fleet_id.as_deref());
        arg_opt(
            &mut cmd,
            "target_agent_id",
            event.target_agent_id.as_deref(),
        );
        arg_opt(&mut cmd, "prev_rev", event.prev_rev);
        arg_opt(&mut cmd, "new_rev", event.new_rev);
        arg_opt(&mut cmd, "identity_revision", event.identity_revision);
        arg_opt(&mut cmd, "denial_reason", event.denial_reason.as_deref());
        arg_opt(&mut cmd, "payload_json", event.payload_json.as_deref());
        let stream_id: String = cmd
            .query_async(&mut conn)
            .await
            .context("XADD coop:audit:events")?;
        Ok(stream_id)
    }

    // ── Results ────────────────────────────────────────────────────────

    pub async fn put_result(&self, result: &StoredResult) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::result(&result.task_id);
        let json = serde_json::to_string(result)?;
        let mut pipe = redis::pipe();
        pipe.set(&key, json);
        if let Some(ttl) = self.result_ttl_secs() {
            pipe.expire(&key, ttl as i64);
        }
        pipe.query_async::<()>(&mut conn)
            .await
            .context("put result")?;
        Ok(())
    }

    pub async fn get_result(&self, task_id: &str) -> Result<Option<StoredResult>> {
        let mut conn = self.manager();
        let raw: Option<String> = conn
            .get(keys::result(task_id))
            .await
            .context("get result")?;
        raw.map(|s| serde_json::from_str(&s).context("parse result json"))
            .transpose()
    }

    // ── Runs ───────────────────────────────────────────────────────────

    pub async fn put_run(&self, run: &StoredRun) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::run(&run.workflow_id);
        let json = serde_json::to_string(run)?;
        let _: () = conn.set(&key, json).await.context("put run")?;
        Ok(())
    }

    pub async fn get_run(&self, workflow_id: &str) -> Result<Option<StoredRun>> {
        let mut conn = self.manager();
        let raw: Option<String> = conn.get(keys::run(workflow_id)).await.context("get run")?;
        raw.map(|s| serde_json::from_str(&s).context("parse run json"))
            .transpose()
    }
}
