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
    [
        post("/agents/investigate", &["investigate.execute"]),
        get(
            "/agents/investigate/{tenantId}/{insightId}/{correlationId}",
            &["investigate.read"],
        ),
        post("/agents/correlate", &["correlate.execute"]),
        post("/agents/negotiate", &["lindle.negotiate"]),
        post("/agents/optimize-portfolio", &["portfolio.optimize"]),
        post("/agents/feedback", &["feedback.execute"]),
        get(
            "/agents/tenant-profile/{tenantId}",
            &["tenant_profile.read"],
        ),
        post("/agents/contract/request", &["contract.request"]),
        post("/agents/contract/draft", &["contract.draft"]),
        post("/agents/contract/dpa", &["contract.dpa"]),
        get(
            "/agents/contract/{tenantId}/{contractId}",
            &["contract.read"],
        ),
        post("/agents/prepilot/plan", &["prepilot.plan"]),
        post("/agents/prepilot/ask", &["prepilot.ask"]),
        post("/agents/prepilot/synthesize", &["prepilot.synthesize"]),
        post("/agents/onboard", &["onboarding.provision"]),
        get("/agents/onboard/{tenantId}", &["onboarding.status"]),
        get("/agents/runs", &["runs.read"]),
        // Legacy demo skills
        post("/agents/task.execute", &["task.execute"]),
        post("/agents/task.read", &["task.read"]),
    ]
    .concat()
}

fn http_backend_config(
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

/// Build an `agents-http` adapter config for `POST /agents/connect`.
pub fn agents_http_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
) -> AgentBackendConfig {
    http_backend_config(
        id,
        AgentBackendKind::AgentsHttp,
        base_url,
        auth_secret,
        default_agent_routes(),
    )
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
    [
        get("/analysis/getAgents", &["agents.read"]),
        get("/analysis/financeAgent", &["finance.read"]),
        get("/analysis/dataScientistAgent", &["data.read"]),
        post("/decision/negotiate-agent/", &["negotiate.execute"]),
        get("/decision/negotiateAgent", &["negotiate.read"]),
        post_query("/decision/groupChat", &["group_chat.execute"]),
        post_query("/decision/vote", &["vote", "vote.execute"]),
    ]
    .concat()
}

/// Build a `mas` adapter config for `POST /agents/connect`.
pub fn mas_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
) -> AgentBackendConfig {
    http_backend_config(
        id,
        AgentBackendKind::MasHttp,
        base_url,
        auth_secret,
        mas_routes(),
    )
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
