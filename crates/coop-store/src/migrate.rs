//! Schema 1 → 2 backfill ([SECURITY_AND_DATA](../../../docs/SECURITY_AND_DATA.md) §3).
//!
//! Hub Redis layout only (fleet edges, grants SET, drop legacy skill index).
//! Not journey / MCP / procurement business logic — keep independent of recipes.

use crate::connectivity::RedisConn;
use crate::keys;
use anyhow::{Context, Result};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// Run pending hub Redis migrations; sets `coop:meta:schema` = `2`.
pub async fn migrate_to_schema_2(conn: &RedisConn) -> Result<MigrateReport> {
    let mut manager = conn.manager();
    let current: Option<String> = manager.get(keys::schema_marker()).await.ok().flatten();
    if current.as_deref() == Some(keys::SCHEMA_VERSION) {
        return Ok(MigrateReport::default());
    }

    let fleets = migrate_fleet_edges(&mut manager).await?;
    let grants = migrate_fleet_grants(&mut manager).await?;
    let skills = migrate_drop_skill_index(&mut manager).await?;

    let _: () = manager
        .set(keys::schema_marker(), keys::SCHEMA_VERSION)
        .await
        .context("set coop:meta:schema")?;
    Ok(MigrateReport {
        fleets,
        grants,
        skills,
        schema_set: true,
    })
}

#[derive(Debug, Clone, Default)]
pub struct MigrateReport {
    pub fleets: usize,
    pub grants: usize,
    pub skills: usize,
    pub schema_set: bool,
}

/// Phase 1–2: legacy `:members` HASH → edge SET + member HASH + reverse index; DEL legacy.
async fn migrate_fleet_edges(conn: &mut ConnectionManager) -> Result<usize> {
    let fleet_ids: Vec<String> = conn
        .smembers(keys::index_fleets())
        .await
        .unwrap_or_default();
    let mut n = 0;
    for fleet_id in fleet_ids {
        #[allow(deprecated)]
        let legacy_key = keys::fleet_members(&fleet_id);
        let legacy: std::collections::HashMap<String, String> =
            conn.hgetall(&legacy_key).await.unwrap_or_default();
        if legacy.is_empty() {
            continue;
        }
        let member_ids_key = keys::fleet_member_ids(&fleet_id);
        let now = now_millis();
        let mut pipe = redis::pipe();
        for (agent_id, json) in &legacy {
            let v: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::json!({}));
            let tenant = v.get("tenant").and_then(|t| t.as_str()).unwrap_or("shared");
            let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("active");
            let edge = keys::fleet_member(&fleet_id, agent_id);
            pipe.sadd(&member_ids_key, agent_id)
                .hset(&edge, "tenant", tenant)
                .hset(&edge, "kind", "adapter")
                .hset(&edge, "status", status)
                .hset(&edge, "joined_at", &now)
                .hset(&edge, "updated_at", &now)
                .sadd(keys::index_agent_fleets(agent_id), &fleet_id);
        }
        pipe.del(&legacy_key);
        pipe.query_async::<()>(conn)
            .await
            .with_context(|| format!("migrate fleet edges for {fleet_id}"))?;
        n += 1;
    }
    Ok(n)
}

/// Phase 3–4: copy `fleet_ids_json` → `fleet_grants` SET.
async fn migrate_fleet_grants(conn: &mut ConnectionManager) -> Result<usize> {
    let principals: Vec<String> = conn
        .smembers(keys::auth_index_principals())
        .await
        .unwrap_or_default();
    let mut n = 0;
    for agent_id in principals {
        let grants_key = keys::auth_principal_fleet_grants(&agent_id);
        let existing: usize = conn.scard(&grants_key).await.unwrap_or(0);
        if existing > 0 {
            continue;
        }
        let raw: Option<String> = conn
            .hget(keys::auth_principal(&agent_id), "fleet_ids_json")
            .await
            .ok()
            .flatten();
        let Some(raw) = raw else { continue };
        let ids: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        if ids.is_empty() {
            continue;
        }
        let mut pipe = redis::pipe();
        for id in &ids {
            pipe.sadd(&grants_key, id);
        }
        pipe.query_async::<()>(conn)
            .await
            .with_context(|| format!("migrate fleet_grants for {agent_id}"))?;
        n += 1;
    }
    Ok(n)
}

/// Drop leftover global skill index keys (skills live under agents).
async fn migrate_drop_skill_index(conn: &mut ConnectionManager) -> Result<usize> {
    let pattern = "coop:index:skill:*";
    let mut cursor: u64 = 0;
    let mut n = 0;
    loop {
        let (next, keys): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(100)
            .query_async(conn)
            .await
            .unwrap_or((0, Vec::new()));
        if !keys.is_empty() {
            let _: () = conn.del(&keys).await?;
            n += keys.len();
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    Ok(n)
}

fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
