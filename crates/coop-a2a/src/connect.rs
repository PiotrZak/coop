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

fn default_mcp_skills(id: &str) -> Vec<String> {
    match id {
        "lindle-mcp" => vec![
            "list-all-suppliers".into(),
            "list-all-contracts".into(),
            "list-all-invoices".into(),
            "renewal-impact-analysis".into(),
            "supplier-concentration-analysis".into(),
            "top-risk-suppliers".into(),
            "supplier-lookup".into(),
            "vendor-risk-analysis".into(),
            "obligation-status-check".into(),
            "contract-dependency-lookup".into(),
        ],
        "pipeworx" => vec![
            "oc_coverage".into(),
            "oc_tender_search".into(),
            "oc_recent".into(),
            "oc_process_history".into(),
        ],
        _ => vec![],
    }
}

impl ConnectRequest {
    fn into_config(self) -> Result<(AgentBackendConfig, Option<String>, Option<String>), String> {
        let base_url = self.base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err("base_url required".into());
        }
        let secret = self.auth_secret.trim();
        let kind = self
            .kind
            .as_deref()
            .unwrap_or("agents_http")
            .trim()
            .to_ascii_lowercase();
        // MCP may be anonymous (e.g. Pipeworx OCDS); other kinds need a secret.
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
                let skills = if skills.is_empty() {
                    default_mcp_skills(&id)
                } else {
                    skills
                };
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
    let (cfg, fleet_id, for_agent) = req.into_config()?;
    let backend = build_backend(&cfg).ok_or("kind cannot be connected")?;
    backend
        .ensure_ready()
        .await
        .map_err(|e| format!("upstream not ready: {e}"))?;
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
