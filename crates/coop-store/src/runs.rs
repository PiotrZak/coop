//! Temporal run metadata — `coop:run:*`.

use crate::connectivity::RedisConn;
use crate::keys;
use anyhow::{Context, Result};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde::{Deserialize, Serialize};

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

/// Redis-backed Temporal run store (SRP: runs only).
#[derive(Clone)]
pub struct RunStore {
    conn: ConnectionManager,
}

impl RunStore {
    pub fn new(conn: &RedisConn) -> Self {
        Self {
            conn: conn.manager(),
        }
    }

    fn manager(&self) -> ConnectionManager {
        self.conn.clone()
    }

    pub async fn put(&self, run: &StoredRun) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::run(&run.workflow_id);
        let score = run.updated_at as f64;
        let mut pipe = redis::pipe();
        pipe.hset(&key, "workflow_id", &run.workflow_id)
            .hset(&key, "fleet_id", &run.fleet_id)
            .hset(&key, "status", &run.status)
            .hset(&key, "updated_at", run.updated_at.to_string())
            .zadd(
                keys::run_index_by_fleet(&run.fleet_id),
                &run.workflow_id,
                score,
            );
        if let Some(v) = &run.initiated_by_principal {
            pipe.hset(&key, "initiated_by_principal", v);
        }
        if let Some(v) = &run.initiated_by_agent {
            pipe.hset(&key, "initiated_by_agent", v);
        }
        if let Some(v) = run.authorization_revision {
            pipe.hset(&key, "authorization_revision", v.to_string());
        }
        pipe.query_async::<()>(&mut conn).await.context("put run")?;
        Ok(())
    }

    pub async fn put_artifact(&self, workflow_id: &str, stage: &str, value: &str) -> Result<()> {
        let mut conn = self.manager();
        let _: () = conn
            .hset(keys::run_artifacts(workflow_id), stage, value)
            .await
            .context("put run artifact")?;
        Ok(())
    }

    pub async fn get(&self, workflow_id: &str) -> Result<Option<StoredRun>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::run(workflow_id))
            .await
            .context("get run")?;
        if map.is_empty() {
            return Ok(None);
        }
        Ok(Some(StoredRun {
            workflow_id: map
                .get("workflow_id")
                .cloned()
                .unwrap_or_else(|| workflow_id.to_string()),
            fleet_id: map.get("fleet_id").cloned().unwrap_or_default(),
            status: map
                .get("status")
                .cloned()
                .unwrap_or_else(|| "running".into()),
            initiated_by_principal: map.get("initiated_by_principal").cloned(),
            initiated_by_agent: map.get("initiated_by_agent").cloned(),
            authorization_revision: map
                .get("authorization_revision")
                .and_then(|r| r.parse().ok()),
            updated_at: map
                .get("updated_at")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0),
        }))
    }
}
