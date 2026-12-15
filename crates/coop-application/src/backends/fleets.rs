//! Load fleets from `COOP_FLEETS_JSON`.

use crate::backends::env_nonempty;
use anyhow::{bail, Context, Result};
use coop_domain::{Fleet, FleetAgent};

/// `COOP_FLEETS_JSON` = `[{"id":"…","agents":[…]}]`
pub fn fleets_from_env() -> Result<Vec<Fleet>> {
    let Some(raw) = env_nonempty("COOP_FLEETS_JSON") else {
        return Ok(Vec::new());
    };
    let fleets: Vec<Fleet> = serde_json::from_str(&raw).context("parse COOP_FLEETS_JSON")?;
    for f in &fleets {
        if f.id.trim().is_empty() {
            bail!("COOP_FLEETS_JSON entry missing id");
        }
        if f.agents.is_empty() {
            bail!("fleet `{}` has no agents", f.id);
        }
    }
    Ok(fleets)
}

/// Demo fleet aligned with demo API keys (`agent-a` / `agent-b`).
/// Systems-only: former speakers are roster members with tenant labels.
pub fn demo_procurement_fleet() -> Fleet {
    Fleet {
        id: "ProcureIQ".into(),
        agents: vec![
            FleetAgent::agent("agent-a", "tenant-a"),
            FleetAgent::agent("agent-b", "tenant-b"),
            FleetAgent::system("procurement-orchestrator"),
            FleetAgent::system("agents-http"),
            FleetAgent::system("mas"),
            FleetAgent::system("mcp"),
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
        assert_eq!(f.members().count(), 6);
        assert_eq!(f.get("agent-a").unwrap().role, FleetRole::System);
        assert!(f.contains("mas"));
        assert!(f.contains("mcp"));
    }
}
