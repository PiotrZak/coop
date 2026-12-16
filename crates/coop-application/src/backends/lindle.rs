//! Lindle AgentsHttp + MCP factories.

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
use crate::backends::routes::{get, post};
use crate::backends::url_secret;
use anyhow::Result;

/// Live Lindle Agents surface → Coop skills.
/// Path `{params}` filled from message data (`tenantId` falls back to `default_tenant_id`).
pub fn default_agent_routes() -> Vec<SkillRoute> {
    let mut r = Vec::new();
    r.extend(post("/agents/investigate", &["investigate.execute"]));
    r.extend(get(
        "/agents/investigate/{tenantId}/{insightId}/{correlationId}",
        &["investigate.read"],
    ));
    r.extend(post("/agents/correlate", &["correlate.execute"]));
    r.extend(post("/agents/negotiate", &["lindle.negotiate"]));
    r.extend(post("/agents/optimize-portfolio", &["portfolio.optimize"]));
    r.extend(post("/agents/feedback", &["feedback.execute"]));
    r.extend(get(
        "/agents/tenant-profile/{tenantId}",
        &["tenant_profile.read"],
    ));
    r.extend(post("/agents/contract/request", &["contract.request"]));
    r.extend(post("/agents/contract/draft", &["contract.draft"]));
    r.extend(post("/agents/contract/dpa", &["contract.dpa"]));
    r.extend(get(
        "/agents/contract/{tenantId}/{contractId}",
        &["contract.read"],
    ));
    r.extend(post("/agents/prepilot/plan", &["prepilot.plan"]));
    r.extend(post("/agents/prepilot/ask", &["prepilot.ask"]));
    r.extend(post("/agents/prepilot/synthesize", &["prepilot.synthesize"]));
    r.extend(post("/agents/onboard", &["onboarding.provision"]));
    r.extend(get(
        "/agents/onboard/{tenantId}",
        &["onboarding.status"],
    ));
    r.extend(get("/agents/runs", &["runs.read"]));
    // Legacy demo skills
    r.extend(post("/agents/task.execute", &["task.execute"]));
    r.extend(post("/agents/task.read", &["task.read"]));
    r
}

pub fn lindle_orleans_from_env() -> Result<Option<AgentBackendConfig>> {
    let Some((base_url, auth_secret)) = url_secret("AGENTS_SERVICE_URL", "AGENTS_INTERNAL_SECRET")?
    else {
        return Ok(None);
    };
    Ok(Some(agents_http_config(
        "agents-http",
        base_url,
        auth_secret,
    )))
}

/// Build an `agents-http` adapter config (env seed or `POST /agents/connect`).
pub fn agents_http_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
) -> AgentBackendConfig {
    let routes = default_agent_routes();
    let skills: Vec<String> = routes.iter().map(|r| r.skill.clone()).collect();
    AgentBackendConfig {
        id: id.into(),
        kind: AgentBackendKind::AgentsHttp,
        base_url: base_url.into().trim_end_matches('/').into(),
        auth_secret: auth_secret.into(),
        auth_style: AuthStyle::BearerAndLindleHeader,
        health_path: "/health".into(),
        default_tenant_id: "demo-tenant".into(),
        skills,
        priority: 10,
        required: false,
        routes,
    }
}

pub fn lindle_mcp_from_env() -> Result<Option<AgentBackendConfig>> {
    let Some((base_url, auth_secret)) = url_secret("COOP_MCP_URL", "MCP_SERVER_SECRET")? else {
        return Ok(None);
    };
    Ok(Some(mcp_config(
        "mcp",
        base_url,
        auth_secret,
        vec!["task.read".into()],
    )))
}

/// Build an MCP adapter config (env seed or `POST /agents/connect`).
pub fn mcp_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
    skills: Vec<String>,
) -> AgentBackendConfig {
    let base_url = base_url.into().trim_end_matches('/').to_string();
    AgentBackendConfig {
        id: id.into(),
        kind: AgentBackendKind::Mcp,
        base_url,
        auth_secret: auth_secret.into(),
        auth_style: AuthStyle::McpSecret,
        health_path: "/mcp/".into(),
        default_tenant_id: "demo-tenant".into(),
        skills: if skills.is_empty() {
            vec!["task.read".into()]
        } else {
            skills
        },
        priority: 0,
        required: false,
        routes: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_covers_live_lindle_agents() {
        let r = default_agent_routes();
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
            "prepilot.plan",
            "prepilot.ask",
            "prepilot.synthesize",
            "onboarding.provision",
            "onboarding.status",
            "runs.read",
        ] {
            assert!(r.iter().any(|x| x.skill == skill), "missing skill {skill}");
        }
    }
}
