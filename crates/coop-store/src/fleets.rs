//! Fleet roster persistence — edge SET + per-member HASH + reverse index.

use crate::audit::{AuditEvent, AuditStore};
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
        let member_ids_key = keys::fleet_member_ids(&fleet.id);
        let now = now_millis();
        let existing_created: Option<String> = conn.hget(&key, "created_at").await.ok().flatten();
        let prev_rev: Option<u64> = conn
            .hget::<_, _, Option<String>>(&key, "revision")
            .await
            .ok()
            .flatten()
            .and_then(|r| r.parse().ok());

        // Drop legacy blob + rebuild edges from domain snapshot.
        #[allow(deprecated)]
        let legacy = keys::fleet_members(&fleet.id);
        let _: () = conn.del(&legacy).await.unwrap_or(());

        let existing_ids: Vec<String> = conn.smembers(&member_ids_key).await.unwrap_or_default();
        for old_id in &existing_ids {
            if !fleet.agents.iter().any(|a| a.id == *old_id) {
                let _: () = conn.del(keys::fleet_member(&fleet.id, old_id)).await?;
                let _: () = conn
                    .srem(keys::index_agent_fleets(old_id), &fleet.id)
                    .await?;
            }
        }
        let _: () = conn.del(&member_ids_key).await?;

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
        } else {
            pipe.hdel(&key, "name");
        }
        for agent in &fleet.agents {
            let edge = keys::fleet_member(&fleet.id, &agent.id);
            pipe.sadd(&member_ids_key, &agent.id)
                .hset(&edge, "tenant", &agent.tenant)
                .hset(&edge, "kind", "adapter")
                .hset(&edge, "status", agent.status.as_str())
                .hset(&edge, "updated_at", &now)
                .hset(&edge, "joined_at", &now)
                .sadd(keys::index_agent_fleets(&agent.id), &fleet.id);
        }
        pipe.query_async::<()>(&mut conn)
            .await
            .context("put fleet")?;

        let _ = AuditStore::from_manager(self.conn.clone())
            .append(&AuditEvent {
                actor_id: "hub".into(),
                action: "fleet.updated".into(),
                fleet_id: Some(fleet.id.clone()),
                prev_rev,
                new_rev: Some(fleet.revision),
                ..Default::default()
            })
            .await;
        Ok(())
    }

    pub async fn get_fleet(&self, id: &str) -> Result<Option<Fleet>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> =
            conn.hgetall(keys::fleet(id)).await.context("get fleet")?;
        if map.is_empty() {
            return Ok(None);
        }
        let agents = self.load_members(id).await?;
        Ok(Some(fleet_from_hash(&map, agents)?))
    }

    /// Active membership edge for AuthZ (revision-aware caller supplies fleet HASH separately).
    pub async fn get_member(&self, fleet_id: &str, agent_id: &str) -> Result<Option<FleetAgent>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::fleet_member(fleet_id, agent_id))
            .await
            .context("get fleet member")?;
        if map.is_empty() {
            return Ok(None);
        }
        Ok(Some(member_from_hash(agent_id, &map)))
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

    async fn load_members(&self, fleet_id: &str) -> Result<Vec<FleetAgent>> {
        let mut conn = self.manager();
        let ids: Vec<String> = conn
            .smembers(keys::fleet_member_ids(fleet_id))
            .await
            .unwrap_or_default();
        if !ids.is_empty() {
            let mut agents = Vec::with_capacity(ids.len());
            for agent_id in ids {
                let map: std::collections::HashMap<String, String> = conn
                    .hgetall(keys::fleet_member(fleet_id, &agent_id))
                    .await?;
                if map.is_empty() {
                    continue;
                }
                agents.push(member_from_hash(&agent_id, &map));
            }
            return Ok(agents);
        }

        // Dual-read legacy HASH blob once (pre-schema-2).
        #[allow(deprecated)]
        let legacy_key = keys::fleet_members(fleet_id);
        let legacy: std::collections::HashMap<String, String> = conn.hgetall(legacy_key).await?;
        let mut agents = Vec::new();
        for (agent_id, json) in legacy {
            let v: serde_json::Value = serde_json::from_str(&json).context("fleet member json")?;
            let tenant = v
                .get("tenant")
                .and_then(|t| t.as_str())
                .unwrap_or("shared")
                .to_string();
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
        Ok(agents)
    }
}

fn member_from_hash(agent_id: &str, map: &std::collections::HashMap<String, String>) -> FleetAgent {
    let tenant = map
        .get("tenant")
        .cloned()
        .unwrap_or_else(|| "shared".into());
    let status = match map.get("status").map(|s| s.as_str()).unwrap_or("active") {
        "suspended" => MemberStatus::Suspended,
        _ => MemberStatus::Active,
    };
    FleetAgent {
        id: agent_id.to_string(),
        tenant,
        role: FleetRole::System,
        status,
    }
}

fn fleet_from_hash(
    map: &std::collections::HashMap<String, String>,
    agents: Vec<FleetAgent>,
) -> Result<Fleet> {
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
    let name = map.get("name").cloned().filter(|n| !n.trim().is_empty());
    Ok(Fleet {
        id: fleet_id,
        name,
        status,
        revision,
        agents,
    })
}

fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
