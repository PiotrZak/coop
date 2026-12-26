//! Backend factories for `POST /agents/connect`, separated by backend type:
//! - [`lindle`] — Lindle `AgentsHttp`
//! - [`mas`] — MAS FastAPI `MasHttp`
//! - [`mcp`] — MCP servers (`Mcp`, skills discovered via `tools/list`)
//! - [`peers`] — A2A peers (`A2aPeer`)

mod lindle;
mod mas;
mod mcp;
mod peers;

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};

pub use lindle::{agents_http_config, default_agent_routes};
pub use mas::mas_config;
pub use mcp::{mcp_config, mcp_config_with_auth};
pub use peers::peer_config;

pub(super) fn get(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("GET", path, false, skills)
}

pub(super) fn post(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("POST", path, false, skills)
}

/// MAS FastAPI: POST with Query params and empty body.
pub(super) fn post_query(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("POST", path, true, skills)
}

fn map_routes(method: &str, path: &str, query_only: bool, skills: &[&str]) -> Vec<SkillRoute> {
    skills
        .iter()
        .map(|skill| SkillRoute::new(*skill, method, path, query_only))
        .collect()
}

pub(super) fn http_backend_config(
    id: impl Into<String>,
    kind: AgentBackendKind,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
    routes: Vec<SkillRoute>,
) -> AgentBackendConfig {
    let (auth_style, health_path, priority) = match kind {
        AgentBackendKind::AgentsHttp => (AuthStyle::BearerAndLindleHeader, "/health", 10),
        AgentBackendKind::MasHttp => (AuthStyle::Bearer, "/docs", 20),
        _ => unreachable!("only AgentsHttp and MasHttp use http_backend_config"),
    };
    let skills = routes.iter().map(|r| r.skill.clone()).collect();
    AgentBackendConfig {
        id: id.into(),
        kind,
        base_url: base_url.into().trim_end_matches('/').into(),
        auth_secret: auth_secret.into(),
        auth_style,
        health_path: health_path.into(),
        default_tenant_id: "demo-tenant".into(),
        skills,
        priority,
        routes,
    }
}
