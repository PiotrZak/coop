//! Fleet — agents that talk through Coop.
//!
//! Systems-only roster: every member is an invocable system backend (or peer).
//! Principals AuthN separately; gate/dispatch allow = membership on the fleet.
//! Deal counterparties live only on contracts (Lindle), not here.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// How an agent participates in a fleet. Collapsed to systems-only.
///
/// Legacy JSON `"agent"` deserializes as [`FleetRole::System`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FleetRole {
    /// Invocable roster member (adapter, peer, or gate actor id).
    System,
}

impl Serialize for FleetRole {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("system")
    }
}

impl<'de> Deserialize<'de> for FleetRole {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        match s.as_str() {
            "system" | "agent" => Ok(FleetRole::System),
            other => Err(serde::de::Error::unknown_variant(
                other,
                &["system", "agent"],
            )),
        }
    }
}

/// Member edge status (PLAN_FLEETS / PLAN_AUTH_TRUST).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemberStatus {
    #[default]
    Active,
    Suspended,
}

impl MemberStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Suspended => "suspended",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// One entry in a fleet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetAgent {
    pub id: String,
    pub tenant: String,
    pub role: FleetRole,
    #[serde(default)]
    pub status: MemberStatus,
}

impl FleetAgent {
    /// Roster member with a tenant label (legacy speaker ids use this).
    pub fn agent(id: impl Into<String>, tenant: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            tenant: tenant.into(),
            role: FleetRole::System,
            status: MemberStatus::Active,
        }
    }

    /// Shared-tenant system backend.
    pub fn system(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            tenant: "shared".into(),
            role: FleetRole::System,
            status: MemberStatus::Active,
        }
    }

    pub fn is_active(&self) -> bool {
        self.status.is_active()
    }
}

/// Fleet lifecycle (PLAN_FLEETS / PLAN_AUTH_TRUST).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FleetStatus {
    #[default]
    Active,
    Suspended,
    Archived,
}

impl FleetStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Suspended => "suspended",
            Self::Archived => "archived",
        }
    }

    pub fn allows_ops(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Named set of agents for a collaboration / trust boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fleet {
    pub id: String,
    /// Display label — not AuthZ identity (PLAN_FLEETS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub status: FleetStatus,
    /// Monotonic revision for AuthZ freshness (PLAN_AUTH_TRUST Inc 3).
    #[serde(default = "default_revision")]
    pub revision: u64,
    pub agents: Vec<FleetAgent>,
}

fn default_revision() -> u64 {
    1
}

/// Fleet id: `[a-z0-9-]{3,64}` (PLAN_FLEETS).
pub fn validate_fleet_id(id: &str) -> Result<(), &'static str> {
    let b = id.as_bytes();
    if b.len() < 3 || b.len() > 64 {
        return Err("fleet id must be 3–64 chars [a-z0-9-]");
    }
    if !b
        .iter()
        .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    {
        return Err("fleet id must be 3–64 chars [a-z0-9-]");
    }
    Ok(())
}

impl Fleet {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: None,
            status: FleetStatus::Active,
            revision: 1,
            agents: Vec::new(),
        }
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn is_active(&self) -> bool {
        self.status.allows_ops()
    }

    /// Empty roster cannot authorize membership (fail closed).
    pub fn is_empty_roster(&self) -> bool {
        self.agents.is_empty()
    }

    /// All roster members (systems-only model).
    pub fn members(&self) -> impl Iterator<Item = &FleetAgent> {
        self.agents.iter()
    }

    /// Alias of [`Self::members`] — kept for older call sites.
    pub fn speakers(&self) -> impl Iterator<Item = &FleetAgent> {
        self.members()
    }

    /// Alias of [`Self::members`] — every member is a system.
    pub fn systems(&self) -> impl Iterator<Item = &FleetAgent> {
        self.members()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.agents.iter().any(|a| a.id == id)
    }

    /// Active membership only (suspended edges do not authorize).
    pub fn contains_active(&self, id: &str) -> bool {
        self.agents.iter().any(|a| a.id == id && a.is_active())
    }

    pub fn get(&self, id: &str) -> Option<&FleetAgent> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn bump_revision(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }

    pub fn ensure_system(&mut self, id: impl Into<String>) {
        let id = id.into();
        if self.get(&id).is_none() {
            self.agents.push(FleetAgent::system(id));
            self.bump_revision();
        }
    }

    /// Add or reactivate a member edge (idempotent). Returns whether revision changed.
    pub fn upsert_member(&mut self, agent: FleetAgent) -> bool {
        if let Some(existing) = self.agents.iter_mut().find(|a| a.id == agent.id) {
            let changed = existing.status != MemberStatus::Active
                || existing.tenant != agent.tenant
                || existing.role != agent.role;
            existing.tenant = agent.tenant;
            existing.role = agent.role;
            existing.status = MemberStatus::Active;
            if changed {
                self.bump_revision();
            }
            return changed;
        }
        self.agents.push(FleetAgent {
            status: MemberStatus::Active,
            ..agent
        });
        self.bump_revision();
        true
    }

    /// Suspend a member edge (idempotent). Missing member is a no-op (no revision bump).
    pub fn suspend_member(&mut self, agent_id: &str) -> bool {
        let Some(existing) = self.agents.iter_mut().find(|a| a.id == agent_id) else {
            return false;
        };
        if existing.status == MemberStatus::Suspended {
            return false;
        }
        existing.status = MemberStatus::Suspended;
        self.bump_revision();
        true
    }

    /// Upsert fleet by id, then ensure `agent_id` is a system member.
    pub fn ensure_system_in(fleets: &mut Vec<Fleet>, fleet_id: &str, agent_id: &str) {
        match fleets.iter_mut().find(|f| f.id == fleet_id) {
            Some(f) => f.ensure_system(agent_id),
            None => {
                let mut f = Fleet::new(fleet_id);
                f.ensure_system(agent_id);
                fleets.push(f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_fleet_id_rules() {
        assert!(validate_fleet_id("procurement").is_ok());
        assert!(validate_fleet_id("ab").is_err());
        assert!(validate_fleet_id("Bad_ID").is_err());
        assert!(validate_fleet_id(&"a".repeat(65)).is_err());
    }

    #[test]
    fn upsert_and_suspend_member_idempotent() {
        let mut f = Fleet::new("procurement");
        assert!(f.upsert_member(FleetAgent::system("agents-http")));
        assert_eq!(f.revision, 2);
        assert!(!f.upsert_member(FleetAgent::system("agents-http")));
        assert_eq!(f.revision, 2);
        assert!(f.suspend_member("agents-http"));
        assert_eq!(f.revision, 3);
        assert!(!f.suspend_member("agents-http"));
        assert!(f.upsert_member(FleetAgent::system("agents-http")));
        assert!(f.contains_active("agents-http"));
    }

    #[test]
    fn systems_only_roster() {
        let f = Fleet {
            id: "ProcureIQ".into(),
            name: None,
            status: FleetStatus::Active,
            revision: 1,
            agents: vec![
                FleetAgent::system("procurement-orchestrator"),
                FleetAgent::system("agents-http"),
                FleetAgent::system("mcp-lindle"),
                FleetAgent::system("pipeworx"),
            ],
        };
        assert_eq!(f.members().count(), 4);
        assert_eq!(f.speakers().count(), 4);
        assert_eq!(f.systems().count(), 4);
        assert_eq!(f.get("agents-http").unwrap().role, FleetRole::System);
        assert!(f.contains("mcp-lindle"));
        assert!(!f.contains("nobody"));
        assert!(!f.contains("agent-a"));
    }

    #[test]
    fn legacy_agent_json_deserializes_as_system() {
        let raw = r#"{"id":"a","tenant":"t","role":"agent"}"#;
        let a: FleetAgent = serde_json::from_str(raw).unwrap();
        assert_eq!(a.role, FleetRole::System);
        let out = serde_json::to_value(&a).unwrap();
        assert_eq!(out["role"], "system");
    }
}
