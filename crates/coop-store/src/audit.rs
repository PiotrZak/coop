//! Append-only security audit — `coop:audit:events` STREAM.

use crate::connectivity::RedisConn;
use crate::keys;
use anyhow::{Context, Result};
use redis::aio::ConnectionManager;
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

/// Redis STREAM append helper (SRP: audit only).
#[derive(Clone)]
pub struct AuditStore {
    conn: ConnectionManager,
}

impl AuditStore {
    pub fn new(conn: &RedisConn) -> Self {
        Self {
            conn: conn.manager(),
        }
    }

    pub(crate) fn from_manager(conn: ConnectionManager) -> Self {
        Self { conn }
    }

    fn manager(&self) -> ConnectionManager {
        self.conn.clone()
    }

    pub async fn append(&self, event: &AuditEvent) -> Result<String> {
        let mut conn = self.manager();
        let event_id = Uuid::new_v4().to_string();
        let ts = now_millis();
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
        if let Some(v) = &event.request_id {
            cmd.arg("request_id").arg(v);
        }
        if let Some(v) = &event.fleet_id {
            cmd.arg("fleet_id").arg(v);
        }
        if let Some(v) = &event.target_agent_id {
            cmd.arg("target_agent_id").arg(v);
        }
        if let Some(v) = event.prev_rev {
            cmd.arg("prev_rev").arg(v.to_string());
        }
        if let Some(v) = event.new_rev {
            cmd.arg("new_rev").arg(v.to_string());
        }
        if let Some(v) = event.identity_revision {
            cmd.arg("identity_revision").arg(v.to_string());
        }
        if let Some(v) = &event.denial_reason {
            cmd.arg("denial_reason").arg(v);
        }
        if let Some(v) = &event.payload_json {
            cmd.arg("payload_json").arg(v);
        }
        let stream_id: String = cmd
            .query_async(&mut conn)
            .await
            .context("XADD coop:audit:events")?;
        Ok(stream_id)
    }
}

fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
