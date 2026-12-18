//! A2A hop answers — `coop:result:*` (no secrets).

use crate::connectivity::RedisConn;
use crate::keys;
use anyhow::{Context, Result};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde::{Deserialize, Serialize};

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

/// Redis-backed hop result store (SRP: results only).
#[derive(Clone)]
pub struct ResultStore {
    conn: ConnectionManager,
    ttl_secs: Option<u64>,
}

impl ResultStore {
    pub fn new(conn: &RedisConn, ttl_secs: Option<u64>) -> Self {
        Self {
            conn: conn.manager(),
            ttl_secs,
        }
    }

    fn manager(&self) -> ConnectionManager {
        self.conn.clone()
    }

    pub async fn put(&self, result: &StoredResult) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::result(&result.task_id);
        let score = result.created_at as f64;
        let mut pipe = redis::pipe();
        pipe.hset(&key, "task_id", &result.task_id)
            .hset(&key, "status", &result.status)
            .hset(&key, "artifact_json", &result.artifact_json)
            .hset(&key, "created_at", result.created_at.to_string());
        if let Some(v) = &result.hops_json {
            pipe.hset(&key, "hops_json", v);
        }
        if let Some(v) = &result.fleet_id {
            pipe.hset(&key, "fleet_id", v);
        }
        if let Some(v) = &result.skill {
            pipe.hset(&key, "skill", v);
        }
        if let Some(v) = &result.target_agent {
            pipe.hset(&key, "target_agent", v);
        }
        if let Some(v) = &result.principal_id {
            pipe.hset(&key, "principal_id", v);
        }
        if let Some(v) = &result.agent_id {
            pipe.hset(&key, "agent_id", v);
        }
        if let Some(v) = &result.assurance {
            pipe.hset(&key, "assurance", v);
        }
        if let Some(v) = result.identity_revision {
            pipe.hset(&key, "identity_revision", v.to_string());
        }
        if let Some(v) = result.fleet_revision {
            pipe.hset(&key, "fleet_revision", v.to_string());
        }
        if let Some(agent) = result
            .agent_id
            .as_deref()
            .or(result.principal_id.as_deref())
        {
            pipe.zadd(keys::result_index_by_agent(agent), &result.task_id, score);
        }
        if let Some(fleet) = &result.fleet_id {
            pipe.zadd(keys::result_index_by_fleet(fleet), &result.task_id, score);
        }
        if let Some(ttl) = self.ttl_secs {
            pipe.expire(&key, ttl as i64);
        }
        pipe.query_async::<()>(&mut conn)
            .await
            .context("put result")?;
        Ok(())
    }

    pub async fn get(&self, task_id: &str) -> Result<Option<StoredResult>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::result(task_id))
            .await
            .context("get result")?;
        if map.is_empty() {
            return Ok(None);
        }
        Ok(Some(StoredResult {
            task_id: map
                .get("task_id")
                .cloned()
                .unwrap_or_else(|| task_id.to_string()),
            fleet_id: map.get("fleet_id").cloned(),
            skill: map.get("skill").cloned(),
            target_agent: map.get("target_agent").cloned(),
            principal_id: map.get("principal_id").cloned(),
            agent_id: map.get("agent_id").cloned(),
            status: map.get("status").cloned().unwrap_or_else(|| "ok".into()),
            assurance: map.get("assurance").cloned(),
            identity_revision: map.get("identity_revision").and_then(|r| r.parse().ok()),
            fleet_revision: map.get("fleet_revision").and_then(|r| r.parse().ok()),
            artifact_json: map
                .get("artifact_json")
                .cloned()
                .unwrap_or_else(|| "{}".into()),
            hops_json: map.get("hops_json").cloned(),
            created_at: map
                .get("created_at")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0),
        }))
    }
}

/// Extract `[{id, target_agent, skill, status}]` from a sequence artifact (if present).
pub fn hops_summary_json(artifact_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(artifact_json).ok()?;
    let hops = v
        .pointer("/artifact/data/hops")
        .or_else(|| v.pointer("/data/hops"))
        .or_else(|| v.get("hops"))?;
    let hops = hops.as_array()?;
    let summary: Vec<serde_json::Value> = hops
        .iter()
        .map(|h| {
            serde_json::json!({
                "id": h.get("id"),
                "target_agent": h.get("target_agent"),
                "skill": h.get("skill"),
                "status": h.get("status"),
                "error": h.get("error"),
                "quality": h.get("quality"),
            })
        })
        .collect();
    serde_json::to_string(&summary).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hops_summary_from_sequence_artifact() {
        let raw = r#"{"artifact":{"data":{"hops":[
          {"id":"0.pull.suppliers","target_agent":"mcp-lindle","skill":"list-all-suppliers","status":"ok"},
          {"id":"0.push.ocds","target_agent":"pipeworx","skill":"oc_tender_search","status":"ok"}
        ]}}}"#;
        let s = hops_summary_json(raw).expect("summary");
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2);
        assert_eq!(v[0]["target_agent"], "mcp-lindle");
        assert_eq!(v[1]["target_agent"], "pipeworx");
    }
}
