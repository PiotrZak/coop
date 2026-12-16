//! Agent registry persistence (adapters, routes, encrypted outbound secrets).

use crate::connectivity::RedisConn;
use crate::crypto::{decrypt, encrypt};
use crate::keys;
use anyhow::{anyhow, bail, Context, Result};
use coop_registry::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// Redis-backed agent adapter registry (SRP: agents only).
#[derive(Clone)]
pub struct AgentStore {
    conn: ConnectionManager,
    kek: Option<[u8; 32]>,
}

impl AgentStore {
    pub fn new(conn: &RedisConn, kek: Option<[u8; 32]>) -> Self {
        Self {
            conn: conn.manager(),
            kek,
        }
    }

    fn manager(&self) -> ConnectionManager {
        self.conn.clone()
    }

    pub async fn put_agent(&self, cfg: &AgentBackendConfig, enabled: bool) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::agent(&cfg.id);
        let skills = serde_json::to_string(&cfg.skills)?;
        redis::pipe()
            .hset(&key, "id", &cfg.id)
            .hset(&key, "kind", kind_str(cfg.kind))
            .hset(&key, "base_url", &cfg.base_url)
            .hset(&key, "auth_style", auth_style_str(cfg.auth_style))
            .hset(&key, "health_path", &cfg.health_path)
            .hset(&key, "default_tenant_id", &cfg.default_tenant_id)
            .hset(&key, "skills_json", skills)
            .hset(&key, "priority", cfg.priority as i64)
            .hset(&key, "required", if cfg.required { "1" } else { "0" })
            .hset(&key, "enabled", if enabled { "1" } else { "0" })
            .sadd(keys::index_agents(), &cfg.id)
            .query_async::<()>(&mut conn)
            .await
            .context("put agent")?;

        let routes_key = keys::agent_routes(&cfg.id);
        let _: () = conn.del(&routes_key).await?;
        for route in &cfg.routes {
            let json = serde_json::to_string(route)?;
            let _: () = conn.hset(&routes_key, &route.skill, json).await?;
        }

        for skill in &cfg.skills {
            let _: () = conn
                .zadd(keys::index_skill(skill), &cfg.id, cfg.priority as f64)
                .await?;
        }

        if !cfg.auth_secret.is_empty() {
            self.put_agent_secret(&cfg.id, &cfg.auth_secret).await?;
        }
        Ok(())
    }

    pub async fn put_agent_secret(&self, agent_id: &str, plaintext: &str) -> Result<()> {
        let kek = self.kek.as_ref().ok_or_else(|| {
            anyhow!("COOP_SECRETS_KEK required to write agent `{agent_id}` secret")
        })?;
        let blob = encrypt(plaintext, kek)?;
        let mut conn = self.manager();
        let _: () = conn
            .set(keys::agent_secret(agent_id), blob)
            .await
            .context("put agent secret")?;
        Ok(())
    }

    pub async fn put_mcp_scope(
        &self,
        agent_id: &str,
        fleet_id: Option<&str>,
        for_agent: Option<&str>,
    ) -> Result<()> {
        let mut conn = self.manager();
        redis::pipe()
            .hset(
                keys::agent(agent_id),
                "mcp_fleet_id",
                fleet_id.unwrap_or(""),
            )
            .hset(
                keys::agent(agent_id),
                "mcp_for_agent",
                for_agent.unwrap_or(""),
            )
            .query_async::<()>(&mut conn)
            .await?;
        Ok(())
    }

    pub async fn get_mcp_scope(&self, agent_id: &str) -> Result<(Option<String>, Option<String>)> {
        let mut conn = self.manager();
        let (fleet_id, for_agent): (Option<String>, Option<String>) = redis::cmd("HMGET")
            .arg(keys::agent(agent_id))
            .arg("mcp_fleet_id")
            .arg("mcp_for_agent")
            .query_async(&mut conn)
            .await?;
        Ok((
            fleet_id.filter(|s| !s.is_empty()),
            for_agent.filter(|s| !s.is_empty()),
        ))
    }

    pub async fn get_agent_secret(&self, agent_id: &str) -> Result<Option<String>> {
        let mut conn = self.manager();
        let blob: Option<String> = conn.get(keys::agent_secret(agent_id)).await?;
        let Some(blob) = blob else {
            return Ok(None);
        };
        let kek = self.kek.as_ref().ok_or_else(|| {
            anyhow!("COOP_SECRETS_KEK required to decrypt agent `{agent_id}` secret")
        })?;
        Ok(Some(decrypt(&blob, kek)?))
    }

    pub async fn get_agent(&self, id: &str) -> Result<Option<AgentBackendConfig>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> =
            conn.hgetall(keys::agent(id)).await.context("get agent")?;
        if map.is_empty() {
            return Ok(None);
        }
        if map.get("enabled").map(|s| s.as_str()) == Some("0") {
            return Ok(None);
        }

        let routes_map: std::collections::HashMap<String, String> =
            conn.hgetall(keys::agent_routes(id)).await?;
        let mut routes = Vec::new();
        for (_skill, json) in routes_map {
            routes.push(serde_json::from_str(&json).context("skill route json")?);
        }

        let secret = self.get_agent_secret(id).await?.unwrap_or_default();
        Ok(Some(agent_from_hash(&map, routes, secret)?))
    }

    pub async fn list_agents(&self) -> Result<Vec<AgentBackendConfig>> {
        let mut conn = self.manager();
        let ids: Vec<String> = conn.smembers(keys::index_agents()).await?;
        let mut out = Vec::new();
        for id in ids {
            if let Some(cfg) = self.get_agent(&id).await? {
                out.push(cfg);
            }
        }
        out.sort_by_key(|b| b.priority);
        Ok(out)
    }
}

fn agent_from_hash(
    map: &std::collections::HashMap<String, String>,
    routes: Vec<SkillRoute>,
    auth_secret: String,
) -> Result<AgentBackendConfig> {
    let id = map
        .get("id")
        .cloned()
        .ok_or_else(|| anyhow!("agent missing id"))?;
    let kind = parse_kind(map.get("kind").map(|s| s.as_str()).unwrap_or(""))?;
    let auth_style = parse_auth_style(map.get("auth_style").map(|s| s.as_str()).unwrap_or(""))?;
    let skills: Vec<String> = map
        .get("skills_json")
        .map(|s| serde_json::from_str(s))
        .transpose()
        .context("skills_json")?
        .unwrap_or_default();
    let priority: u32 = map
        .get("priority")
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    // Connect-first: never treat Redis agents as boot-fatal (legacy required=1 ignored).
    let _ = map.get("required");
    Ok(AgentBackendConfig {
        id,
        kind,
        base_url: map.get("base_url").cloned().unwrap_or_default(),
        auth_secret,
        auth_style,
        health_path: map
            .get("health_path")
            .cloned()
            .unwrap_or_else(|| "/health".into()),
        default_tenant_id: map
            .get("default_tenant_id")
            .cloned()
            .unwrap_or_else(|| "demo-tenant".into()),
        skills,
        priority,
        required: false,
        routes,
    })
}

fn kind_str(k: AgentBackendKind) -> &'static str {
    match k {
        AgentBackendKind::AgentsHttp => "agents_http",
        AgentBackendKind::Mcp => "mcp",
        AgentBackendKind::A2aPeer => "a2a_peer",
        AgentBackendKind::MasHttp => "mas_http",
        AgentBackendKind::LocalOrchestrator => "local_orchestrator",
    }
}

fn parse_kind(s: &str) -> Result<AgentBackendKind> {
    Ok(match s {
        "agents_http" => AgentBackendKind::AgentsHttp,
        "mcp" => AgentBackendKind::Mcp,
        "a2a_peer" => AgentBackendKind::A2aPeer,
        "mas_http" => AgentBackendKind::MasHttp,
        "local_orchestrator" => AgentBackendKind::LocalOrchestrator,
        other => bail!("unknown agent kind `{other}`"),
    })
}

fn auth_style_str(a: AuthStyle) -> &'static str {
    match a {
        AuthStyle::Bearer => "bearer",
        AuthStyle::BearerAndLindleHeader => "bearer_and_lindle_header",
        AuthStyle::McpSecret => "mcp_secret",
    }
}

fn parse_auth_style(s: &str) -> Result<AuthStyle> {
    Ok(match s {
        "bearer" => AuthStyle::Bearer,
        "bearer_and_lindle_header" => AuthStyle::BearerAndLindleHeader,
        "mcp_secret" => AuthStyle::McpSecret,
        other => bail!("unknown auth_style `{other}`"),
    })
}
