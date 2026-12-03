//! Lindle Orleans AgentsHttp + MCP factories.

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
use crate::backends::routes::{routes_from_default, routes_from_json};
use crate::backends::{env_nonempty, skills_csv, url_secret};
use anyhow::Result;

/// Live Lindle Backend.Agents surface → Coop skills.
/// Paths may include `{tenantId}`, `{insightId}`, `{correlationId}`, `{contractId}`
/// filled from message data (or `default_tenant_id` for tenantId).
const DEFAULT_AGENT_ROUTES: &[(&str, &str, bool, &[&str])] = &[
    (
        "POST",
        "/agents/investigate",
        false,
        &["investigate.execute"],
    ),
    (
        "GET",
        "/agents/investigate/{tenantId}/{insightId}/{correlationId}",
        false,
        &["investigate.read"],
    ),
    ("POST", "/agents/correlate", false, &["correlate.execute"]),
    ("POST", "/agents/negotiate", false, &["lindle.negotiate"]),
    (
        "POST",
        "/agents/optimize-portfolio",
        false,
        &["portfolio.optimize"],
    ),
    ("POST", "/agents/feedback", false, &["feedback.execute"]),
    (
        "GET",
        "/agents/tenant-profile/{tenantId}",
        false,
        &["tenant_profile.read"],
    ),
    (
        "POST",
        "/agents/contract/request",
        false,
        &["contract.request"],
    ),
    ("POST", "/agents/contract/draft", false, &["contract.draft"]),
    ("POST", "/agents/contract/dpa", false, &["contract.dpa"]),
    (
        "GET",
        "/agents/contract/{tenantId}/{contractId}",
        false,
        &["contract.read"],
    ),
    ("GET", "/agents/runs", false, &["runs.read"]),
    // Legacy opaque demo skills (still advertised)
    ("POST", "/agents/task.execute", false, &["task.execute"]),
    ("POST", "/agents/task.read", false, &["task.read"]),
];

pub fn lindle_orleans_from_env() -> Result<Option<AgentBackendConfig>> {
    let Some((base_url, auth_secret)) = url_secret("AGENTS_SERVICE_URL", "AGENTS_INTERNAL_SECRET")?
    else {
        return Ok(None);
    };

    let routes = if let Some(raw) = env_nonempty("AGENTS_ROUTES_JSON") {
        routes_from_json(&raw, "AGENTS_ROUTES_JSON")?
    } else {
        let defaults = routes_from_default(DEFAULT_AGENT_ROUTES);
        // Optional filter; unknown names become opaque POST /agents/{skill}.
        match env_nonempty("COOP_AGENTS_SKILLS") {
            Some(csv) => {
                let want: Vec<String> = csv
                    .split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
                    .collect();
                let filtered: Vec<SkillRoute> = defaults
                    .into_iter()
                    .filter(|r| want.iter().any(|s| s == &r.skill))
                    .collect();
                if filtered.is_empty() {
                    want.into_iter()
                        .map(|s| SkillRoute::new(s.clone(), "POST", format!("/agents/{s}"), false))
                        .collect()
                } else {
                    filtered
                }
            }
            None => defaults,
        }
    };
    let skills: Vec<String> = routes.iter().map(|r| r.skill.clone()).collect();

    Ok(Some(AgentBackendConfig {
        id: "agents-http".into(),
        kind: AgentBackendKind::AgentsHttp,
        base_url,
        auth_secret,
        auth_style: AuthStyle::BearerAndLindleHeader,
        health_path: "/health".into(),
        default_tenant_id: "demo-tenant".into(),
        skills,
        priority: 10,
        required: true,
        routes,
    }))
}

pub fn lindle_mcp_from_env() -> Result<Option<AgentBackendConfig>> {
    let pair = match url_secret("COOP_MCP_URL", "MCP_SERVER_SECRET")? {
        Some(p) => Some(p),
        None => url_secret("LINDLE_MCP_URL", "MCP_SERVER_SECRET")?,
    };
    let Some((base_url, auth_secret)) = pair else {
        return Ok(None);
    };
    Ok(Some(AgentBackendConfig {
        id: "mcp".into(),
        kind: AgentBackendKind::Mcp,
        base_url,
        auth_secret,
        auth_style: AuthStyle::McpSecret,
        health_path: "/mcp".into(),
        default_tenant_id: "demo-tenant".into(),
        skills: skills_csv("COOP_MCP_SKILLS", &["task.read"]),
        priority: 0,
        required: false,
        routes: vec![],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_covers_live_lindle_agents() {
        let r = routes_from_default(DEFAULT_AGENT_ROUTES);
        for skill in [
            "investigate.execute",
            "correlate.execute",
            "lindle.negotiate",
            "portfolio.optimize",
            "feedback.execute",
            "tenant_profile.read",
            "contract.request",
            "contract.draft",
            "contract.dpa",
            "contract.read",
            "runs.read",
        ] {
            assert!(r.iter().any(|x| x.skill == skill), "missing skill {skill}");
        }
    }
}
