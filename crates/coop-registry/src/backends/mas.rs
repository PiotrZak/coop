//! MAS FastAPI `MasHttp` backend factory (`POST /agents/connect` kind=`mas`).

use super::{get, http_backend_config, post, post_query};
use crate::backend::{AgentBackendConfig, AgentBackendKind, SkillRoute};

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mas_default_has_vote_and_finance() {
        let r = mas_routes();
        assert!(r.iter().any(|x| x.skill == "vote" && x.query_only));
        assert!(r.iter().any(|x| x.skill == "finance.read"));
    }
}
