//! In-hub `procurement-orchestrator` peer config.

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle};
use crate::backends::env_flag;
use anyhow::Result;

/// Off by default in prod (`COOP_PROCUREMENT_ORCHESTRATOR=1` enables demo in-hub sequencer).
/// Temporal owns multi-hop waits in production.
pub fn procurement_orchestrator_from_env() -> Result<Option<AgentBackendConfig>> {
    if !env_flag("COOP_PROCUREMENT_ORCHESTRATOR", false) {
        return Ok(None);
    }

    Ok(Some(AgentBackendConfig {
        id: "procurement-orchestrator".into(),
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
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn orchestrator_env_flag() {
        let _g = ENV_LOCK.lock().unwrap();
        std::env::remove_var("COOP_PROCUREMENT_ORCHESTRATOR");
        assert!(procurement_orchestrator_from_env().unwrap().is_none());

        std::env::set_var("COOP_PROCUREMENT_ORCHESTRATOR", "1");
        let cfg = procurement_orchestrator_from_env().unwrap().unwrap();
        assert_eq!(cfg.id, "procurement-orchestrator");
        assert!(cfg.supports("procurement.sequence"));
        assert!(!cfg.supports("capability.journey"));
        std::env::remove_var("COOP_PROCUREMENT_ORCHESTRATOR");
    }
}
