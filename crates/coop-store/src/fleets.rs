//! Fleet roster persistence.

use crate::connectivity::RedisConn;
use crate::keys;
use anyhow::{anyhow, Context, Result};
use coop_domain::{Fleet, FleetAgent, FleetRole, FleetStatus, MemberStatus};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// Redis-backed fleet roster (SRP: fleets only).
#[derive(Clone)]
pub struct FleetStore {
    conn: ConnectionManager,
}

impl FleetStore {
    pub fn new(conn: &RedisConn) -> Self {
        Self {
            conn: conn.manager(),
        }
    }

    fn manager(&self) -> ConnectionManager {
        self.conn.clone()
    }

    pub async fn put_fleet(&self, fleet: &Fleet) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::fleet(&fleet.id);
        let members_key = keys::fleet_members(&fleet.id);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis().to_string())
            .unwrap_or_default();
        let existing_created: Option<String> = conn.hget(&key, "created_at").await.ok().flatten();
        let mut pipe = redis::pipe();
        pipe.hset(&key, "id", &fleet.id)
            .hset(&key, "status", fleet.status.as_str())
            .hset(&key, "revision", fleet.revision.to_string())
            .hset(&key, "updated_at", &now)
            .hset(
                &key,
                "created_at",
                existing_created.as_deref().unwrap_or(&now),
            )
            .sadd(keys::index_fleets(), &fleet.id);
        if let Some(name) = &fleet.name {
            pipe.hset(&key, "name", name);
        }
        pipe.query_async::<()>(&mut conn)
            .await
            .context("put fleet")?;

        let _: () = conn.del(&members_key).await?;
        for agent in &fleet.agents {
            // Systems-only: always persist as "system" (legacy "agent" still reads as System).
            let json = serde_json::json!({
                "tenant": agent.tenant,
                "role": "system",
                "status": agent.status.as_str(),
            });
            let _: () = conn.hset(&members_key, &agent.id, json.to_string()).await?;
        }
        Ok(())
    }

    pub async fn get_fleet(&self, id: &str) -> Result<Option<Fleet>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> =
            conn.hgetall(keys::fleet(id)).await.context("get fleet")?;
        if map.is_empty() {
            return Ok(None);
        }
        let members: std::collections::HashMap<String, String> =
            conn.hgetall(keys::fleet_members(id)).await?;
        let mut agents = Vec::new();
        for (agent_id, json) in members {
            let v: serde_json::Value = serde_json::from_str(&json).context("fleet member json")?;
            let tenant = v
                .get("tenant")
                .and_then(|t| t.as_str())
                .unwrap_or("shared")
                .to_string();
            // Legacy "agent" → System
            let _ = v.get("role");
            let status = match v.get("status").and_then(|s| s.as_str()).unwrap_or("active") {
                "suspended" => MemberStatus::Suspended,
                _ => MemberStatus::Active,
            };
            agents.push(FleetAgent {
                id: agent_id,
                tenant,
                role: FleetRole::System,
                status,
            });
        }
        let fleet_id = map
            .get("id")
            .cloned()
            .ok_or_else(|| anyhow!("fleet missing id"))?;
        let status = match map.get("status").map(|s| s.as_str()).unwrap_or("active") {
            "suspended" => FleetStatus::Suspended,
            "archived" => FleetStatus::Archived,
            _ => FleetStatus::Active,
        };
        let revision = map
            .get("revision")
            .and_then(|r| r.parse().ok())
            .unwrap_or(1);
        let name = map
            .get("name")
            .cloned()
            .filter(|n| !n.trim().is_empty());
        Ok(Some(Fleet {
            id: fleet_id,
            name,
            status,
            revision,
            agents,
        }))
    }

    pub async fn list_fleets(&self) -> Result<Vec<Fleet>> {
        let mut conn = self.manager();
        let ids: Vec<String> = conn.smembers(keys::index_fleets()).await?;
        let mut out = Vec::new();
        for id in ids {
            if let Some(f) = self.get_fleet(&id).await? {
                out.push(f);
            }
        }
        Ok(out)
    }
}
