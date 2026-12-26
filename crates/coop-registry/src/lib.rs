//! Registry BC — skill→route catalogs, backend configs, and AuthZ scope mapping.
//!
//! Backends/fleets are registered via Identity-gated `POST /agents/connect` (or Redis).
//! Journey hop **recipes** live in `coop-recipes` (shared hop vocabulary).

pub mod agent_catalog;
pub mod backend;
mod backends;

pub use agent_catalog::{reconcile_agent_routes, reconcile_backends};
pub use backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, RegistryConfig, SkillRoute};
pub use backends::{
    agents_http_config, default_agent_routes, mas_config, mcp_config, mcp_config_with_auth,
    peer_config,
};

use anyhow::{bail, Result};
use coop_domain::Scope;

/// Map an opaque skill id to the hub AuthZ scope.
///
/// `agent.register` → `agent:register`; `*.read` → `task:read`; `*.consult` → `agent:consult`;
/// `peer.message` → `tool:invoke`; else `task:execute`.
pub fn for_skill(skill: &str) -> Result<Scope> {
    let s = skill.trim();
    if s.is_empty() {
        bail!("missing skill");
    }
    Ok(if s == "agent.register" || s == "agents.connect" {
        Scope::AgentRegister
    } else if s.ends_with(".read") {
        Scope::TaskRead
    } else if s.ends_with(".consult") {
        Scope::AgentConsult
    } else if s == "peer.message" {
        Scope::ToolInvoke
    } else {
        Scope::TaskExecute
    })
}
