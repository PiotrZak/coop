//! Agent registry persistence (adapters, routes, encrypted outbound secrets).
//!
//! Skills live under the agent: `coop:agent:{id}:skills` (SET).

use crate::crypto::{decrypt, encrypt};
use crate::keys;
use crate::store::CoopStore;
use anyhow::{anyhow, bail, Context, Result};
use coop_registry::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
use redis::AsyncCommands;

impl CoopStore {
    pub async fn put_agent(&self, cfg: &AgentBackendConfig, enabled: bool) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::agent(&cfg.id);
        let skills_key = keys::agent_skills(&cfg.id);

        let _: () = conn.del(&skills_key).await?;
        if !cfg.skills.is_empty() {
            let _: () = conn.sadd(&skills_key, &cfg.skills).await?;
        }

        redis::pipe()
            .hset(&key, "id", &cfg.id)
            .hset(&key, "kind", kind_str(cfg.kind))
            .hset(&key, "base_url", &cfg.base_url)
            .hset(&key, "auth_style", auth_style_str(cfg.auth_style))
            .hset(&key, "health_path", &cfg.health_path)
            .hset(&key, "default_tenant_id", &cfg.default_tenant_id)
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

        if !cfg.auth_secret.is_empty() {
            self.put_agent_secret(&cfg.id, &cfg.auth_secret).await?;
        }
        Ok(())
    }

    pub async fn put_agent_secret(&self, agent_id: &str, plaintext: &str) -> Result<()> {
        let kek = self.kek().ok_or_else(|| {
            anyhow!("COOP_SECRETS_KEK required to write agent `{agent_id}` secret")
        })?;
        let blob = encrypt(plaintext, &kek)?;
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
        let kek = self.kek().ok_or_else(|| {
            anyhow!("COOP_SECRETS_KEK required to decrypt agent `{agent_id}` secret")
        })?;
        Ok(Some(decrypt(&blob, &kek)?))
    }

    pub async fn get_agent(&self, id: &str) -> Result<Option<AgentBackendConfig>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> =
            conn.hgetall(keys::agent(id)).await.context("get agent")?;
        if !is_active_agent(id, &map) {
            return Ok(None);
        }
        let routes_map: std::collections::HashMap<String, String> =
            conn.hgetall(keys::agent_routes(id)).await?;
        let skills: Vec<String> = conn
            .smembers(keys::agent_skills(id))
            .await
            .unwrap_or_default();
        let blob: Option<String> = conn.get(keys::agent_secret(id)).await?;
        Ok(Some(self.build_agent(id, &map, routes_map, skills, blob)?))
    }

    pub async fn list_agents(&self) -> Result<Vec<AgentBackendConfig>> {
        let mut conn = self.manager();
        let ids: Vec<String> = conn.smembers(keys::index_agents()).await?;
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut pipe = redis::pipe();
        for id in &ids {
            pipe.hgetall(keys::agent(id));
        }
        let maps: Vec<std::collections::HashMap<String, String>> =
            pipe.query_async(&mut conn).await.context("list agents")?;
        let active: Vec<(String, std::collections::HashMap<String, String>)> = ids
            .into_iter()
            .zip(maps)
            .filter(|(id, map)| is_active_agent(id, map))
            .collect();
        if active.is_empty() {
            return Ok(Vec::new());
        }

        let mut routes_pipe = redis::pipe();
        let mut skills_pipe = redis::pipe();
        let mut secret_pipe = redis::pipe();
        for (id, _) in &active {
            routes_pipe.hgetall(keys::agent_routes(id));
            skills_pipe.smembers(keys::agent_skills(id));
            secret_pipe.get(keys::agent_secret(id));
        }
        let routes_maps: Vec<std::collections::HashMap<String, String>> =
            routes_pipe.query_async(&mut conn).await?;
        let skills_lists: Vec<Vec<String>> = skills_pipe.query_async(&mut conn).await?;
        let secret_blobs: Vec<Option<String>> = secret_pipe.query_async(&mut conn).await?;

        let mut out = Vec::with_capacity(active.len());
        for (((id, map), routes_map), (skills, blob)) in active
            .into_iter()
            .zip(routes_maps)
            .zip(skills_lists.into_iter().zip(secret_blobs))
        {
            out.push(self.build_agent(&id, &map, routes_map, skills, blob)?);
        }
        out.sort_by_key(|b| b.priority);
        Ok(out)
    }

    fn build_agent(
        &self,
        id: &str,
        map: &std::collections::HashMap<String, String>,
        routes_map: std::collections::HashMap<String, String>,
        mut skills: Vec<String>,
        secret_blob: Option<String>,
    ) -> Result<AgentBackendConfig> {
        let mut routes = Vec::with_capacity(routes_map.len());
        for (_skill, json) in routes_map {
            routes.push(serde_json::from_str(&json).context("skill route json")?);
        }
        skills.sort();
        let secret = match secret_blob {
            Some(blob) => {
                let kek = self.kek().ok_or_else(|| {
                    anyhow!("COOP_SECRETS_KEK required to decrypt agent `{id}` secret")
                })?;
                decrypt(&blob, &kek)?
            }
            None => String::new(),
        };
        agent_from_hash(map, routes, skills, secret)
    }
}

fn is_active_agent(id: &str, map: &std::collections::HashMap<String, String>) -> bool {
    if map.is_empty() || map.get("enabled").map(|s| s.as_str()) == Some("0") {
        return false;
    }
    if map.get("kind").map(|s| s.as_str()) == Some("local_orchestrator") {
        tracing::info!(agent_id = %id, "skipping retired local_orchestrator agent in Redis");
        return false;
    }
    true
}

fn agent_from_hash(
    map: &std::collections::HashMap<String, String>,
    routes: Vec<SkillRoute>,
    skills: Vec<String>,
    auth_secret: String,
) -> Result<AgentBackendConfig> {
    let id = map
        .get("id")
        .cloned()
        .ok_or_else(|| anyhow!("agent missing id"))?;
    let kind = parse_kind(map.get("kind").map(|s| s.as_str()).unwrap_or(""))?;
    let auth_style = parse_auth_style(map.get("auth_style").map(|s| s.as_str()).unwrap_or(""))?;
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
    }
}

fn parse_kind(s: &str) -> Result<AgentBackendKind> {
    Ok(match s {
        "agents_http" => AgentBackendKind::AgentsHttp,
        "mcp" => AgentBackendKind::Mcp,
        "a2a_peer" => AgentBackendKind::A2aPeer,
        "mas_http" => AgentBackendKind::MasHttp,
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
