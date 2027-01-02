//! Redis key layout — single source of truth ([SECURITY_AND_DATA](../../../docs/SECURITY_AND_DATA.md) §3).

// ── Identity — `coop:auth:*` ──────────────────────────────────────────

pub fn auth_principal(agent_id: &str) -> String {
    format!("coop:auth:principal:{agent_id}")
}

/// SET of credential refs: `api:{hash}` | `mtls:{subject}` | `oidc:…`.
pub fn auth_principal_credentials(agent_id: &str) -> String {
    format!("coop:auth:principal:{agent_id}:credentials")
}

/// SET of fleet ids — scoped Service/Admin grants (authoritative).
pub fn auth_principal_fleet_grants(agent_id: &str) -> String {
    format!("coop:auth:principal:{agent_id}:fleet_grants")
}

pub fn auth_cred_api(key_hash_hex: &str) -> String {
    format!("coop:auth:credential:api:{key_hash_hex}")
}

pub fn auth_cred_mtls(subject: &str) -> String {
    format!("coop:auth:credential:mtls:{subject}")
}

pub fn auth_index_principals() -> &'static str {
    "coop:auth:index:principals"
}

pub fn cred_ref_api(hash: &str) -> String {
    format!("api:{hash}")
}

pub fn cred_ref_mtls(subject: &str) -> String {
    format!("mtls:{subject}")
}

// ── Registry agents — `coop:agent:*` ──────────────────────────────────

pub fn agent(id: &str) -> String {
    format!("coop:agent:{id}")
}

pub fn agent_routes(id: &str) -> String {
    format!("coop:agent:{id}:routes")
}

/// SET of skill ids owned by this agent (not a global skill index).
pub fn agent_skills(id: &str) -> String {
    format!("coop:agent:{id}:skills")
}

pub fn agent_secret(id: &str) -> String {
    format!("coop:agent:{id}:secret")
}

pub fn index_agents() -> &'static str {
    "coop:index:agents"
}

// ── Graph overlays — `coop:graph:*` / `coop:overlay:*` ─────────────────

pub fn graph(id: &str) -> String {
    format!("coop:graph:{id}")
}

pub fn index_graphs() -> &'static str {
    "coop:index:graphs"
}

pub fn overlay(agent_id: &str, skill: &str) -> String {
    format!("coop:overlay:{agent_id}:{skill}")
}

/// SET of overlay skill ids bound to this agent.
pub fn agent_overlays(agent_id: &str) -> String {
    format!("coop:agent:{agent_id}:overlays")
}

pub fn index_overlays() -> &'static str {
    "coop:index:overlays"
}

// ── Registry fleets — `coop:fleet:*` ──────────────────────────────────

pub fn fleet(id: &str) -> String {
    format!("coop:fleet:{id}")
}

/// SET of agent ids with a member edge (active or suspended).
pub fn fleet_member_ids(id: &str) -> String {
    format!("coop:fleet:{id}:member_ids")
}

/// Per-member edge HASH.
pub fn fleet_member(fleet_id: &str, agent_id: &str) -> String {
    format!("coop:fleet:{fleet_id}:member:{agent_id}")
}

/// Reverse index: fleets that include this agent.
pub fn index_agent_fleets(agent_id: &str) -> String {
    format!("coop:index:agent_fleets:{agent_id}")
}

pub fn index_fleets() -> &'static str {
    "coop:index:fleets"
}

// ── Results / runs ────────────────────────────────────────────────────

pub fn result(task_id: &str) -> String {
    format!("coop:result:{task_id}")
}

pub fn result_artifact(task_id: &str) -> String {
    format!("coop:result:{task_id}:artifact")
}

pub fn result_hops(task_id: &str) -> String {
    format!("coop:result:{task_id}:hops")
}

pub fn run(workflow_id: &str) -> String {
    format!("coop:run:{workflow_id}")
}

/// Self-describing run folder for Redis Insight: `coop:run:{fleet}:{tenant}:{run_suffix}`.
/// Strips a redundant `proc:{fleet}:` prefix from `workflow_id` so folders don't duplicate `{fleet}`.
pub fn run_folder(fleet_id: &str, tenant_id: &str, workflow_id: &str) -> String {
    let fleet = if fleet_id.is_empty() {
        "default"
    } else {
        fleet_id
    };
    let tenant = if tenant_id.is_empty() {
        "shared"
    } else {
        tenant_id
    };
    let prefix = format!("proc:{fleet}:");
    let suffix = workflow_id
        .strip_prefix(&prefix)
        .or_else(|| workflow_id.strip_prefix("proc:"))
        .unwrap_or(workflow_id);
    format!("coop:run:{fleet}:{tenant}:{suffix}")
}

pub fn run_folder_steps(fleet_id: &str, tenant_id: &str, workflow_id: &str) -> String {
    format!("{}:steps", run_folder(fleet_id, tenant_id, workflow_id))
}

// ── Audit / meta ──────────────────────────────────────────────────────

pub fn audit_events() -> &'static str {
    "coop:audit:events"
}

pub fn schema_marker() -> &'static str {
    "coop:meta:schema"
}

/// Target schema version for this redesign.
pub const SCHEMA_VERSION: &str = "2";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_folder_strips_redundant_proc_fleet_prefix() {
        assert_eq!(
            run_folder("procurement", "nvidia", "proc:procurement:contract:draft-1"),
            "coop:run:procurement:nvidia:contract:draft-1"
        );
        assert_eq!(
            run_folder("procurement", "nvidia", "nvidia-risk-1"),
            "coop:run:procurement:nvidia:nvidia-risk-1"
        );
    }

    #[test]
    fn overlay_keys_keep_skill_dots() {
        assert_eq!(graph("g1"), "coop:graph:g1");
        assert_eq!(
            overlay("agents-http", "contract.draft"),
            "coop:overlay:agents-http:contract.draft"
        );
        assert_eq!(
            agent_overlays("agents-http"),
            "coop:agent:agents-http:overlays"
        );
    }
}
