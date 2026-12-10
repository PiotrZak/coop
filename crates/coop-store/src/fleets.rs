//! Fleet roster persistence.

use crate::connectivity::RedisConn;
use crate::keys;
use anyhow::{anyhow, Context, Result};
use coop_domain::{Fleet, FleetAgent, FleetRole};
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
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis().to_string())
            .unwrap_or_default();

        redis::pipe()
            .hset(&key, "id", &fleet.id)
            .hset(&key, "created_at", &created)
            .sadd(keys::index_fleets(), &fleet.id)
            .query_async::<()>(&mut conn)
            .await
            .context("put fleet")?;

        let _: () = conn.del(&members_key).await?;
        for agent in &fleet.agents {
            let json = serde_json::json!({
                "tenant": agent.tenant,
                "role": match agent.role {
                    FleetRole::Agent => "agent",
                    FleetRole::System => "system",
                },
            });
            let _: () = conn
                .hset(&members_key, &agent.id, json.to_string())
                .await?;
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
            let role = match v.get("role").and_then(|r| r.as_str()).unwrap_or("agent") {
                "system" => FleetRole::System,
                _ => FleetRole::Agent,
            };
            agents.push(FleetAgent {
                id: agent_id,
                tenant,
                role,
            });
        }
        let fleet_id = map
            .get("id")
            .cloned()
            .ok_or_else(|| anyhow!("fleet missing id"))?;
        Ok(Some(Fleet {
            id: fleet_id,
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
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }
}
