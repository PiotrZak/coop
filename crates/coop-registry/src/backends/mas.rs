//! MAS FastAPI skill→route factory (`POST /agents/connect` kind=mas).

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
use crate::backends::routes::{get, post, post_query};

fn default_routes() -> Vec<SkillRoute> {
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
    let routes = default_routes();
    let skills: Vec<String> = routes.iter().map(|r| r.skill.clone()).collect();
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
        required: false,
        routes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_vote_and_finance() {
        let r = default_routes();
        assert!(r.iter().any(|x| x.skill == "vote" && x.query_only));
        assert!(r.iter().any(|x| x.skill == "finance.read"));
    }
}
