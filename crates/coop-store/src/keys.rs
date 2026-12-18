//! Redis key layout. Auth lives under `coop:auth:*` with principal↔credential links.

// ── Auth namespace ─────────────────────────────────────────────────────

pub fn auth_principal(agent_id: &str) -> String {
    format!("coop:auth:principal:{agent_id}")
}

/// SET of credential refs owned by a principal: `api:{hash}` | `mtls:{subject}`.
pub fn auth_principal_credentials(agent_id: &str) -> String {
    format!("coop:auth:principal:{agent_id}:credentials")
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

// ── Agents / fleets (unchanged namespaces) ────────────────────────────

pub fn agent(id: &str) -> String {
    format!("coop:agent:{id}")
}

pub fn agent_routes(id: &str) -> String {
    format!("coop:agent:{id}:routes")
}

/// SET of skill ids owned by this agent (skills live under the agent, not a global index).
pub fn agent_skills(id: &str) -> String {
    format!("coop:agent:{id}:skills")
}

pub fn agent_secret(id: &str) -> String {
    format!("coop:agent:{id}:secret")
}

pub fn index_agents() -> &'static str {
    "coop:index:agents"
}

/// Legacy global skill→agent ZSET — no longer written; deleted on migrate/put.
#[deprecated(note = "skills live under coop:agent:{id}:skills")]
pub fn index_skill(skill: &str) -> String {
    format!("coop:index:skill:{skill}")
}

pub fn fleet(id: &str) -> String {
    format!("coop:fleet:{id}")
}

pub fn fleet_members(id: &str) -> String {
    format!("coop:fleet:{id}:members")
}

pub fn index_fleets() -> &'static str {
    "coop:index:fleets"
}

pub fn audit_log() -> &'static str {
    "coop:audit:log"
}

pub fn seeded_marker() -> &'static str {
    "coop:meta:seeded"
}
