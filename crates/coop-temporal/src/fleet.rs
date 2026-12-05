//! Fleet roster parsing + validation (domain rules, no HTTP).

use serde_json::Value;

use crate::types::FleetSnapshot;

const ORCHESTRATOR: &str = "procurement-orchestrator";

/// Parse Coop `GET /fleets/{id}` JSON into a validated snapshot.
pub fn parse_fleet(fleet_id: &str, body: &Value) -> anyhow::Result<FleetSnapshot> {
    let id = body
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(fleet_id)
        .to_string();
    let agents = body
        .get("agents")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut speakers = Vec::new();
    let mut systems = Vec::new();
    for a in &agents {
        let aid = a
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        match a.get("role").and_then(|v| v.as_str()).unwrap_or("") {
            "agent" => speakers.push(aid),
            "system" => systems.push(aid),
            _ => {}
        }
    }

    if speakers.is_empty() {
        anyhow::bail!("fleet `{id}` has no speakers (role: agent)");
    }
    if !systems.iter().any(|s| s == ORCHESTRATOR) {
        anyhow::bail!(
            "fleet `{id}` missing system `{ORCHESTRATOR}` (needed for procurement.sequence)"
        );
    }

    Ok(FleetSnapshot {
        id,
        speakers,
        systems,
    })
}

impl FleetSnapshot {
    pub fn allows_speaker(&self, actor: &str) -> bool {
        self.speakers.iter().any(|a| a == actor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_speakers_and_systems() {
        let body = json!({
            "id": "procurement",
            "agents": [
                { "id": "agent-a", "role": "agent" },
                { "id": "procurement-orchestrator", "role": "system" }
            ]
        });
        let fleet = parse_fleet("procurement", &body).unwrap();
        assert!(fleet.allows_speaker("agent-a"));
        assert!(!fleet.allows_speaker("stranger"));
    }

    #[test]
    fn rejects_missing_orchestrator() {
        let body = json!({
            "id": "x",
            "agents": [{ "id": "agent-a", "role": "agent" }]
        });
        assert!(parse_fleet("x", &body).is_err());
    }
}
