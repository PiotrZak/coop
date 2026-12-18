//! Demo fleet helper (tests only). Env `COOP_FLEETS_JSON` seed is not a product API.

/// Demo fleet for tests — systems-only roster.
#[cfg(test)]
pub fn demo_procurement_fleet() -> coop_domain::Fleet {
    use coop_domain::{Fleet, FleetAgent, FleetStatus};
    Fleet {
        id: "ProcureIQ".into(),
        name: None,
        status: FleetStatus::Active,
        revision: 1,
        agents: vec![
            FleetAgent::agent("agent-a", "tenant-a"),
            FleetAgent::agent("agent-b", "tenant-b"),
            FleetAgent::system("procurement-orchestrator"),
            FleetAgent::system("agents-http"),
            FleetAgent::system("mas"),
            FleetAgent::system("mcp-lindle"),
            FleetAgent::system("pipeworx"),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coop_domain::FleetRole;

    #[test]
    fn demo_systems_only() {
        let f = demo_procurement_fleet();
        assert_eq!(f.id, "ProcureIQ");
        assert_eq!(f.members().count(), 7);
        assert_eq!(f.get("agent-a").unwrap().role, FleetRole::System);
        assert!(f.contains("mas"));
        assert!(f.contains("mcp-lindle"));
        assert!(f.contains("pipeworx"));
    }
}
