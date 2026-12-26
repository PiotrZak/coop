//! Skill string → AuthZ [`Scope`] (Registry / Routing vocabulary — not Identity).

use anyhow::{bail, Result};
use coop_domain::Scope;

/// Map an opaque skill id to the hub AuthZ scope.
///
/// `agent.register` → agent:register; `*.read` → task:read; `*.consult` → agent:consult;
/// `peer.message` → tool:invoke; else task:execute.
pub fn for_skill(skill: &str) -> Result<Scope> {
    let s = skill.trim();
    if s.is_empty() {
        bail!("missing skill");
    }
    Ok(if s == "agent.register" || s == "agents.connect" {
        Scope::AgentRegister
    } else if s.ends_with(".read") {
        Scope::TaskRead
    } else if s.ends_with(".consult") {
        Scope::AgentConsult
    } else if s == "peer.message" {
        Scope::ToolInvoke
    } else {
        Scope::TaskExecute
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_map_to_expected_scopes() {
        assert_eq!(for_skill("task.read").unwrap(), Scope::TaskRead);
        assert_eq!(for_skill("agent.consult").unwrap(), Scope::AgentConsult);
        assert_eq!(for_skill("peer.message").unwrap(), Scope::ToolInvoke);
        for skill in [
            "oc_coverage",
            "search_policy",
            "list-all-suppliers",
            "web_search_exa",
            "web_fetch_exa",
        ] {
            assert_eq!(for_skill(skill).unwrap(), Scope::TaskExecute, "{skill}");
        }
    }
}
