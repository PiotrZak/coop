//! Registry runtime config — backends + fleets loaded from Redis / connect (not env seed).

use crate::backend::AgentBackendConfig;
use crate::backends::procurement_orchestrator_from_env;
use anyhow::Result;
use coop_domain::Fleet;

#[derive(Debug, Clone, Default)]
pub struct RegistryConfig {
    pub backends: Vec<AgentBackendConfig>,
    pub fleets: Vec<Fleet>,
}

impl RegistryConfig {
    /// Boot seed: empty registry (+ optional in-hub sequencer when flagged).
    /// Lindle / MAS / MCP / peers / fleets come from Redis or `POST /agents/connect`.
    pub fn from_env() -> Result<Self> {
        warn_deprecated_env_seeds();

        let mut backends = Vec::new();
        if let Some(b) = procurement_orchestrator_from_env()? {
            backends.push(b);
        }
        backends.sort_by_key(|b| b.priority);

        Ok(Self {
            backends,
            fleets: Vec::new(),
        })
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

fn warn_deprecated_env_seeds() {
    const DEPRECATED: &[&str] = &[
        "AGENTS_SERVICE_URL",
        "AGENTS_INTERNAL_SECRET",
        "MAS_BASE_URL",
        "MAS_SECRET",
        "COOP_MCP_URL",
        "MCP_SERVER_SECRET",
        "COOP_PEERS_JSON",
        "COOP_FLEETS_JSON",
    ];
    for var in DEPRECATED {
        if std::env::var(var)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .is_some()
        {
            tracing::warn!(
                %var,
                "env backend/fleet seed ignored — register via POST /agents/connect (Identity-gated)"
            );
        }
    }
}
