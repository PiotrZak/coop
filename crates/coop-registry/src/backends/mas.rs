//! MAS FastAPI `MasHttp` route catalog (`kind = mas`).

use super::{get, post, post_query};
use crate::backend::SkillRoute;

/// Default MAS skill → HTTP route mappings.
pub fn mas_routes() -> Vec<SkillRoute> {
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
