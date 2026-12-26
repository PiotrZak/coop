//! Runtime upstream registration (`POST /agents/connect`) — Registry BC.
//! Authorized via Identity (`agent.register` permission; assurance step-up is P2).

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::card::McpBinding;
use crate::registry_http::build_backend;
use coop_domain::Fleet;
use coop_registry::{
    agents_http_config, mas_config, mcp_config_with_auth, peer_config, AgentBackendConfig,
    AgentBackendKind, AuthStyle,
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct ConnectRequest {
    pub id: Option<String>,
    pub base_url: String,
    pub auth_secret: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub skills: Option<Vec<String>>,
    #[serde(default)]
    pub fleet_id: Option<String>,
    /// MCP only — advertise as supporting this agent on the Agent Card.
    #[serde(default)]
    pub for_agent: Option<String>,
    /// MCP only — `bearer` (hosted Pipeworx) or `mcp_secret` (default, Lindle-style).
    #[serde(default)]
    pub auth_style: Option<String>,
    /// Override adapter default tenant (Lindle path `{tenantId}` fallback).
    #[serde(default)]
    pub default_tenant_id: Option<String>,
}

pub struct Connected {
    pub id: String,
    pub mcp: Option<McpBinding>,
}

/// Ready backend + optional fleet / for_agent scope (apply under locks after await).
pub struct Prepared {
    pub backend: Arc<dyn AgentBackend>,
    pub fleet_id: Option<String>,
    pub for_agent: Option<String>,
}

fn opt(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl ConnectRequest {
    fn into_config(self) -> Result<(AgentBackendConfig, Option<String>, Option<String>), String> {
        let kind = self
            .kind
            .as_deref()
            .unwrap_or("agents_http")
            .trim()
            .to_ascii_lowercase();
        let trimmed = self.base_url.trim();
        // MCP base_url is the complete endpoint; preserve its path and trailing slash.
        let base_url = if kind == "mcp" {
            trimmed.to_string()
        } else {
            trimmed.trim_end_matches('/').to_string()
        };
        if base_url.is_empty() {
            return Err("base_url required".into());
        }
        let secret = self.auth_secret.trim();
        // MCP may be anonymous (Pipeworx OCDS, Exa keyless search/fetch).
        // Other kinds need a secret.
        if secret.is_empty() && kind != "mcp" {
            return Err("auth_secret required".into());
        }
        let id = opt(self.id);
        let skills = self.skills.unwrap_or_default();
        let fleet_id = opt(self.fleet_id);
        let for_agent = opt(self.for_agent);
        let default_tenant_id = opt(self.default_tenant_id);
        let mut cfg = match kind.as_str() {
            "agents_http" | "agents-http" => {
                agents_http_config(id.unwrap_or_else(|| "agents-http".into()), base_url, secret)
            }
            "mas" => mas_config(id.unwrap_or_else(|| "mas".into()), base_url, secret),
            "a2a_peer" | "peer" => peer_config(
                id.unwrap_or_else(|| "peer".into()),
                base_url,
                secret,
                skills,
            ),
            "mcp" => {
                let id = id.unwrap_or_else(|| "mcp".into());
                let style = parse_mcp_auth_style(self.auth_style.as_deref())?;
                mcp_config_with_auth(id, base_url, secret, skills, style)
            }
            other => {
                return Err(format!(
                    "unsupported kind `{other}` (use agents_http, mas, a2a_peer, or mcp)"
                ))
            }
        };
        if let Some(tenant) = default_tenant_id {
            cfg.default_tenant_id = tenant;
        }
        Ok((cfg, fleet_id, for_agent))
    }
}

fn parse_mcp_auth_style(raw: Option<&str>) -> Result<AuthStyle, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(AuthStyle::McpSecret),
        Some(s) if s.eq_ignore_ascii_case("bearer") => Ok(AuthStyle::Bearer),
        Some(s) if s.eq_ignore_ascii_case("mcp_secret") || s.eq_ignore_ascii_case("mcp-secret") => {
            Ok(AuthStyle::McpSecret)
        }
        Some(other) => Err(format!(
            "unsupported auth_style `{other}` (use bearer or mcp_secret)"
        )),
    }
}

/// Parse + health-check (no shared locks).
pub async fn prepare(req: ConnectRequest) -> Result<Prepared, String> {
    let (mut cfg, fleet_id, for_agent) = req.into_config()?;
    let mut backend = build_backend(&cfg).ok_or("kind cannot be connected")?;
    backend
        .ensure_ready()
        .await
        .map_err(|e| format!("upstream not ready: {e}"))?;
    if cfg.kind == AgentBackendKind::Mcp {
        let discovered = backend
            .list_mcp_tools()
            .await
            .map_err(|e| format!("upstream not ready: MCP tools/list: {e}"))?
            .unwrap_or_default();
        if discovered.is_empty() {
            return Err("upstream not ready: MCP tools/list returned no tools".into());
        }
        cfg.skills = if cfg.skills.is_empty() {
            discovered
        } else {
            cfg.skills
                .into_iter()
                .filter(|skill| discovered.iter().any(|d| d == skill))
                .collect()
        };
        if cfg.skills.is_empty() {
            return Err("none of the requested MCP skills exist on the server".into());
        }
        backend = build_backend(&cfg).ok_or("kind cannot be connected")?;
    }
    Ok(Prepared {
        backend,
        fleet_id,
        for_agent,
    })
}

/// Upsert registry / fleet / Agent Card MCP ads (call under short locks).
pub fn commit(
    prepared: Prepared,
    registry: &AgentRegistry,
    fleets: &mut Vec<Fleet>,
    mcp: &mut Vec<McpBinding>,
) -> Connected {
    let Prepared {
        backend,
        fleet_id,
        for_agent,
    } = prepared;
    let is_mcp = backend.config().kind == AgentBackendKind::Mcp;
    let id = backend.id().to_string();
    let url = backend.config().base_url.clone();
    registry.upsert(backend);

    if let Some(fid) = &fleet_id {
        Fleet::ensure_system_in(fleets, fid, &id);
    }

    let mcp_ad = is_mcp.then(|| {
        let b = McpBinding {
            id: id.clone(),
            url,
            fleet_id,
            for_agent,
        };
        McpBinding::upsert(mcp, b.clone());
        b
    });

    Connected { id, mcp: mcp_ad }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_connect_keeps_plain_mcp_path() {
        let req: ConnectRequest = serde_json::from_value(serde_json::json!({
            "base_url": "https://mcp.example/mcp",
            "auth_secret": "",
            "kind": "mcp"
        }))
        .unwrap();
        let (cfg, _, _) = req.into_config().unwrap();
        assert_eq!(cfg.base_url, "https://mcp.example/mcp");
    }

    #[test]
    fn mcp_connect_keeps_trailing_slash() {
        let req: ConnectRequest = serde_json::from_value(serde_json::json!({
            "id": "exa",
            "base_url": "https://mcp.exa.ai/mcp/",
            "auth_secret": "",
            "kind": "mcp"
        }))
        .unwrap();
        let (cfg, _, _) = req.into_config().unwrap();
        assert_eq!(cfg.base_url, "https://mcp.exa.ai/mcp/");
    }

    #[test]
    fn mcp_connect_keeps_root_and_custom_urls() {
        for url in [
            "https://mcp.example",
            "https://mcp.example/",
            "https://mcp.example/custom",
            "https://mcp.example/custom/",
            "https://mcp.example/custom/?key=value",
        ] {
            let req: ConnectRequest = serde_json::from_value(serde_json::json!({
                "base_url": format!("  {url}  "),
                "auth_secret": "",
                "kind": "mcp"
            }))
            .unwrap();
            let (cfg, _, _) = req.into_config().unwrap();
            assert_eq!(cfg.base_url, url);
        }
    }
}
