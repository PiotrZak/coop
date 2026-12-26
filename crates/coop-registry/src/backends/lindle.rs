//! Lindle `AgentsHttp` backend factory (`POST /agents/connect` kind=`agents_http`).

use super::{get, http_backend_config, post};
use crate::backend::{AgentBackendConfig, AgentBackendKind, SkillRoute};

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
