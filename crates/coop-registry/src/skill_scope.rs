//! Skill string → AuthZ [`Scope`] (Registry / Routing vocabulary — not Identity).

use anyhow::{bail, Result};
use coop_domain::Scope;

/// Map an opaque skill id to the hub AuthZ scope.
///
/// `agent.register` → agent:register; `*.read` → task:read; `*.consult` → agent:consult;
/// `peer.message` → tool:invoke; read-ish MCP tools → tool:invoke; else task:execute.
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
    } else if is_procurement_mcp_read_skill(s) || is_exa_read_skill(s) {
        // Read-ish MCP tools — Operator may invoke without Act elevation.
        Scope::ToolInvoke
    } else {
        Scope::TaskExecute
    })
}

fn is_procurement_mcp_read_skill(skill: &str) -> bool {
    matches!(
        skill,
        "oc_coverage"
            | "oc_tender_search"
            | "oc_recent"
            | "oc_process_history"
            | "search_policy"
            | "supplier_list"
            | "list_suppliers"
    )
}

/// Hosted Exa tools (public web search/fetch). Read-only; the backend is a third party.
pub fn is_exa_read_skill(skill: &str) -> bool {
    matches!(skill, "web_search_exa" | "web_fetch_exa")
}
