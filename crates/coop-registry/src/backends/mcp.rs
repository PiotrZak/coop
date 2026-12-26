//! MCP backend factory for `POST /agents/connect` (skills discovered via `tools/list`).

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle};

/// Build an MCP adapter config for `POST /agents/connect`.
pub fn mcp_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
    skills: Vec<String>,
) -> AgentBackendConfig {
    mcp_config_with_auth(id, base_url, auth_secret, skills, AuthStyle::McpSecret)
}

/// MCP config with explicit upstream auth style.
pub fn mcp_config_with_auth(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
    skills: Vec<String>,
    auth_style: AuthStyle,
) -> AgentBackendConfig {
    AgentBackendConfig {
        id: id.into(),
        kind: AgentBackendKind::Mcp,
        base_url: base_url.into().trim_end_matches('/').into(),
        auth_secret: auth_secret.into(),
        auth_style,
        health_path: "/mcp/".into(),
        default_tenant_id: "demo-tenant".into(),
        skills,
        priority: 0,
        routes: vec![],
    }
}
