//! Fleet — agents that talk through Coop.
//!
//! Roles: **agent** (converses) vs **system** (orchestrator / backend).
//! Deal counterparties live only on contracts (Lindle), not here.

use serde::{Deserialize, Serialize};

/// How an agent participates in fleet conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FleetRole {
    /// Speaks on the fleet (principal / peer).
    Agent,
    /// Hub helper — orchestrator or backend adapter.
    System,
}

/// One entry in a fleet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FleetAgent {
    pub id: String,
    pub tenant: String,
    pub role: FleetRole,
}

impl FleetAgent {
    pub fn agent(id: impl Into<String>, tenant: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            tenant: tenant.into(),
            role: FleetRole::Agent,
        }
    }

    pub fn system(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            tenant: "shared".into(),
            role: FleetRole::System,
        }
    }
}

/// Named set of agents for a collaboration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fleet {
    pub id: String,
    pub agents: Vec<FleetAgent>,
}

impl Fleet {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            agents: Vec::new(),
        }
    }

    pub fn speakers(&self) -> impl Iterator<Item = &FleetAgent> {
        self.agents.iter().filter(|a| a.role == FleetRole::Agent)
    }

    pub fn systems(&self) -> impl Iterator<Item = &FleetAgent> {
        self.agents.iter().filter(|a| a.role == FleetRole::System)
    }

    pub fn get(&self, id: &str) -> Option<&FleetAgent> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn ensure_system(&mut self, id: impl Into<String>) {
        let id = id.into();
        if self.get(&id).is_none() {
            self.agents.push(FleetAgent::system(id));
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
    fn speakers_vs_systems() {
        let f = Fleet {
            id: "procurement".into(),
            agents: vec![
                FleetAgent::agent("agent-a", "tenant-a"),
                FleetAgent::agent("agent-b", "tenant-b"),
                FleetAgent::system("procurement-orchestrator"),
                FleetAgent::system("agents-http"),
            ],
        };
        assert_eq!(f.speakers().count(), 2);
        assert_eq!(f.systems().count(), 2);
        assert_eq!(f.get("agent-a").unwrap().role, FleetRole::Agent);
    }
}
