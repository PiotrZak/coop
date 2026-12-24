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

pub fn auth_cred_oidc(issuer_hash: &str, sub: &str) -> String {
    format!("coop:auth:credential:oidc:{issuer_hash}:{sub}")
}

pub fn auth_index_principals() -> &'static str {
    "coop:auth:index:principals"
}

pub fn auth_index_agent_principal(agent_id: &str) -> String {
    format!("coop:auth:index:agent_principal:{agent_id}")
}

pub fn cred_ref_api(hash: &str) -> String {
    format!("api:{hash}")
}

pub fn cred_ref_mtls(subject: &str) -> String {
    format!("mtls:{subject}")
}

pub fn cred_ref_oidc(issuer_hash: &str, sub: &str) -> String {
    format!("oidc:{issuer_hash}:{sub}")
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

/// Legacy global skill→agent ZSET — no longer written; deleted on migrate.
#[deprecated(note = "skills live under coop:agent:{id}:skills")]
pub fn index_skill(skill: &str) -> String {
    format!("coop:index:skill:{skill}")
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

/// Legacy single HASH field→JSON roster — dual-read then delete on migrate.
#[deprecated(note = "use fleet_member_ids + fleet_member")]
pub fn fleet_members(id: &str) -> String {
    format!("coop:fleet:{id}:members")
}

// ── Results / runs ────────────────────────────────────────────────────

pub fn result(task_id: &str) -> String {
    format!("coop:result:{task_id}")
}

pub fn result_index_by_agent(agent_id: &str) -> String {
    format!("coop:result:index:by_agent:{agent_id}")
}

pub fn result_index_by_fleet(fleet_id: &str) -> String {
    format!("coop:result:index:by_fleet:{fleet_id}")
}

pub fn run(workflow_id: &str) -> String {
    format!("coop:run:{workflow_id}")
}

pub fn run_artifacts(workflow_id: &str) -> String {
    format!("coop:run:{workflow_id}:artifacts")
}

pub fn run_index_by_fleet(fleet_id: &str) -> String {
    format!("coop:run:index:by_fleet:{fleet_id}")
}

// ── Audit / meta ──────────────────────────────────────────────────────

pub fn audit_events() -> &'static str {
    "coop:audit:events"
}

/// Legacy LIST — stop writing; migrator may leave unread.
#[deprecated(note = "use audit_events STREAM")]
pub fn audit_log() -> &'static str {
    "coop:audit:log"
}

pub fn seeded_marker() -> &'static str {
    "coop:meta:seeded"
}

pub fn schema_marker() -> &'static str {
    "coop:meta:schema"
}

/// Target schema version for this redesign.
pub const SCHEMA_VERSION: &str = "2";
