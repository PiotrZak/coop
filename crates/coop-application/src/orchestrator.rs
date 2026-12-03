//! Hub agent registry + fleet config.

use crate::backend::{AgentBackendConfig, AgentBackendKind};
use crate::backends::{
    demo_procurement_fleet, fleets_from_env, lindle_mcp_from_env, lindle_orleans_from_env,
    mas_from_env, peers_from_env, procurement_orchestrator_from_env,
};
use anyhow::Result;
use coop_domain::Fleet;

#[derive(Debug, Clone, Default)]
pub struct OrchestratorConfig {
    pub backends: Vec<AgentBackendConfig>,
    pub fleets: Vec<Fleet>,
}

impl OrchestratorConfig {
    pub fn from_env() -> Result<Self> {
        let mut backends = Vec::new();
        if let Some(b) = lindle_mcp_from_env()? {
            backends.push(b);
        }
        if let Some(b) = lindle_orleans_from_env()? {
            backends.push(b);
        }
        backends.extend(peers_from_env()?);
        backends.extend(mas_from_env()?);
        if let Some(b) = procurement_orchestrator_from_env()? {
            backends.push(b);
        }
        backends.sort_by_key(|b| b.priority);

        let mut fleets = fleets_from_env()?;
        if fleets.is_empty()
            && backends
                .iter()
                .any(|b| b.kind == AgentBackendKind::LocalOrchestrator)
        {
            fleets.push(demo_procurement_fleet());
        }

        Ok(Self { backends, fleets })
    }

    /// At least one real upstream (not only the in-hub sequencer).
    pub fn has_upstream(&self) -> bool {
        self.backends
            .iter()
            .any(|b| b.kind != AgentBackendKind::LocalOrchestrator)
    }

    pub fn push(&mut self, backend: AgentBackendConfig) {
        self.backends.push(backend);
        self.backends.sort_by_key(|b| b.priority);
    }

    pub fn by_id(&self, agent_id: &str) -> Option<&AgentBackendConfig> {
        self.backends.iter().find(|b| b.id == agent_id)
    }

    pub fn backend_for_skill(&self, skill: &str) -> Option<&AgentBackendConfig> {
        self.backends
            .iter()
            .filter(|b| b.supports(skill))
            .min_by_key(|b| b.priority)
    }

    pub fn fleet(&self, id: &str) -> Option<&Fleet> {
        self.fleets.iter().find(|f| f.id == id)
    }
}
