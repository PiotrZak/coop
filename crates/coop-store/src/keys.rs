//! Redis key layout for Coop Iris (`coop:` prefix).

pub fn principal(agent_id: &str) -> String {
    format!("coop:principal:{agent_id}")
}

pub fn cred_api(key_hash_hex: &str) -> String {
    format!("coop:cred:api:{key_hash_hex}")
}

pub fn cred_mtls(subject: &str) -> String {
    format!("coop:cred:mtls:{subject}")
}

pub fn index_principals() -> &'static str {
    "coop:index:principals"
}

pub fn agent(id: &str) -> String {
    format!("coop:agent:{id}")
}

pub fn agent_routes(id: &str) -> String {
    format!("coop:agent:{id}:routes")
}

pub fn agent_secret(id: &str) -> String {
    format!("coop:agent:{id}:secret")
}

pub fn index_agents() -> &'static str {
    "coop:index:agents"
}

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

/// Marker: set after first successful seed so empty indexes aren't re-seeded forever.
pub fn seeded_marker() -> &'static str {
    "coop:meta:seeded"
}
