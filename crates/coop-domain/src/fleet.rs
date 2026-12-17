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

impl Fleet {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            status: FleetStatus::Active,
            revision: 1,
            agents: Vec::new(),
        }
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

    pub fn ensure_system(&mut self, id: impl Into<String>) {
        let id = id.into();
        if self.get(&id).is_none() {
            self.agents.push(FleetAgent::system(id));
            self.revision = self.revision.saturating_add(1);
        }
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
    fn systems_only_roster() {
        let f = Fleet {
            id: "ProcureIQ".into(),
            status: FleetStatus::Active,
            revision: 1,
            agents: vec![
                FleetAgent::agent("agent-a", "tenant-a"),
                FleetAgent::agent("agent-b", "tenant-b"),
                FleetAgent::system("procurement-orchestrator"),
                FleetAgent::system("agents-http"),
            ],
        };
        assert_eq!(f.members().count(), 4);
        assert_eq!(f.speakers().count(), 4);
        assert_eq!(f.systems().count(), 4);
        assert_eq!(f.get("agent-a").unwrap().role, FleetRole::System);
        assert!(f.contains("agent-a"));
        assert!(!f.contains("nobody"));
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
