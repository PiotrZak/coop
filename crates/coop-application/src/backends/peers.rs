//! A2A peer adapters from `COOP_PEERS_JSON`.

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle};
use anyhow::{bail, Context, Result};
use serde::Deserialize;

#[derive(Deserialize)]
struct PeerJson {
    id: String,
    url: String,
    #[serde(default)]
    secret: String,
    #[serde(default)]
    skills: Option<Vec<String>>,
    #[serde(default)]
    priority: Option<u32>,
    #[serde(default)]
    required: Option<bool>,
}

pub fn peer_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
    skills: Vec<String>,
) -> AgentBackendConfig {
    AgentBackendConfig {
        id: id.into(),
        kind: AgentBackendKind::A2aPeer,
        base_url: base_url.into().trim_end_matches('/').into(),
        auth_secret: auth_secret.into(),
        auth_style: AuthStyle::Bearer,
        health_path: "/.well-known/agent.json".into(),
        default_tenant_id: "shared".into(),
        skills: if skills.is_empty() {
            vec!["peer.message".into()]
        } else {
            skills
        },
        priority: 50,
        required: false,
        routes: vec![],
    }
}

/// `COOP_PEERS_JSON` = `[{"id":"agent-a","url":"http://…","secret":"…"}]`
pub fn peers_from_env() -> Result<Vec<AgentBackendConfig>> {
    use crate::backends::env_nonempty;

    let Some(raw) = env_nonempty("COOP_PEERS_JSON") else {
        return Ok(Vec::new());
    };
    let peers: Vec<PeerJson> = serde_json::from_str(&raw).context("parse COOP_PEERS_JSON")?;
    peers
        .into_iter()
        .map(|p| {
            let id = p.id.trim().to_string();
            if id.is_empty() {
                bail!("COOP_PEERS_JSON entry missing id");
            }
            let base_url = p.url.trim().trim_end_matches('/').to_string();
            if base_url.is_empty() {
                bail!("peer `{id}` missing url");
            }
            let mut cfg = peer_config(id, base_url, p.secret, p.skills.unwrap_or_default());
            if let Some(priority) = p.priority {
                cfg.priority = priority;
            }
            if let Some(required) = p.required {
                cfg.required = required;
            }
            Ok(cfg)
        })
        .collect()
}
