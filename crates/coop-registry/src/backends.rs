//! Backend factories for `POST /agents/connect` (Lindle AgentsHttp, MCP, MAS, A2A peers).

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};

fn map_routes(method: &str, path: &str, query_only: bool, skills: &[&str]) -> Vec<SkillRoute> {
    skills
        .iter()
        .map(|skill| SkillRoute::new(*skill, method, path, query_only))
        .collect()
}

fn get(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("GET", path, false, skills)
}

fn post(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("POST", path, false, skills)
}

/// MAS FastAPI: POST with Query params and empty body.
fn post_query(path: &str, skills: &[&str]) -> Vec<SkillRoute> {
    map_routes("POST", path, true, skills)
}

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
    r.extend(post(
        "/agents/prepilot/synthesize",
        &["prepilot.synthesize"],
    ));
    r.extend(post("/agents/onboard", &["onboarding.provision"]));
    r.extend(get("/agents/onboard/{tenantId}", &["onboarding.status"]));
    r.extend(get("/agents/runs", &["runs.read"]));
    // Legacy demo skills
    r.extend(post("/agents/task.execute", &["task.execute"]));
    r.extend(post("/agents/task.read", &["task.read"]));
    r
}

/// Build an `agents-http` adapter config for `POST /agents/connect`.
pub fn agents_http_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
) -> AgentBackendConfig {
    let routes = default_agent_routes();
    let skills = routes.iter().map(|r| r.skill.clone()).collect();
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
        routes,
    }
}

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

fn mas_routes() -> Vec<SkillRoute> {
    let mut r = Vec::new();
    r.extend(get("/analysis/getAgents", &["agents.read"]));
    r.extend(get("/analysis/financeAgent", &["finance.read"]));
    r.extend(get("/analysis/dataScientistAgent", &["data.read"]));
    r.extend(post("/decision/negotiate-agent/", &["negotiate.execute"]));
    r.extend(get("/decision/negotiateAgent", &["negotiate.read"]));
    r.extend(post_query("/decision/groupChat", &["group_chat.execute"]));
    r.extend(post_query("/decision/vote", &["vote", "vote.execute"]));
    r
}

/// Build a `mas` adapter config for `POST /agents/connect`.
pub fn mas_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
) -> AgentBackendConfig {
    let routes = mas_routes();
    let skills = routes.iter().map(|r| r.skill.clone()).collect();
    AgentBackendConfig {
        id: id.into(),
        kind: AgentBackendKind::MasHttp,
        base_url: base_url.into().trim_end_matches('/').into(),
        auth_secret: auth_secret.into(),
        auth_style: AuthStyle::Bearer,
        health_path: "/docs".into(),
        default_tenant_id: "demo-tenant".into(),
        skills,
        priority: 20,
        routes,
    }
}

/// Build an A2A peer adapter config for `POST /agents/connect`.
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

    #[test]
    fn mas_default_has_vote_and_finance() {
        let r = mas_routes();
        assert!(r.iter().any(|x| x.skill == "vote" && x.query_only));
        assert!(r.iter().any(|x| x.skill == "finance.read"));
    }
}
