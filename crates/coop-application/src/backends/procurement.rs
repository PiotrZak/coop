//! In-hub `procurement-orchestrator` peer config.

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle};
use crate::backends::{env_flag, env_or};
use anyhow::Result;

/// On by default (`COOP_PROCUREMENT_ORCHESTRATOR=0` to disable).
pub fn procurement_orchestrator_from_env() -> Result<Option<AgentBackendConfig>> {
    if !env_flag("COOP_PROCUREMENT_ORCHESTRATOR", true) {
        return Ok(None);
    }

    Ok(Some(AgentBackendConfig {
        id: env_or(
            "COOP_PROCUREMENT_ORCHESTRATOR_ID",
            "procurement-orchestrator",
        ),
        kind: AgentBackendKind::LocalOrchestrator,
        base_url: "local://procurement-orchestrator".into(),
        auth_secret: String::new(),
        auth_style: AuthStyle::Bearer,
        health_path: "/".into(),
        default_tenant_id: "demo-tenant".into(),
        skills: vec!["procurement.sequence".into()],
        priority: 5,
        required: false,
        routes: vec![],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sequence_skill() {
        let cfg = procurement_orchestrator_from_env().unwrap().unwrap();
        assert_eq!(cfg.id, "procurement-orchestrator");
        assert!(cfg.supports("procurement.sequence"));
        assert!(!cfg.supports("procurement.flow2"));
    }
}
