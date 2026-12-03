//! Connect adapters + build Agent Card.

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::card::{security_for_auth, AgentCard, Skill};
use crate::lindle::AgentsHttpClient;
use crate::mas::MasHttpClient;
use crate::mcp::LindleMcpClient;
use crate::peer::A2aPeerClient;
use crate::procurement::ProcurementOrchestrator;
use anyhow::{bail, Result};
use coop_application::{AgentBackendConfig, AgentBackendKind, OrchestratorConfig};
use coop_domain::Scope;
use coop_identity::IdentityAuth;
use std::sync::Arc;

fn build_backend(cfg: &AgentBackendConfig) -> Option<Arc<dyn AgentBackend>> {
    match cfg.kind {
        AgentBackendKind::AgentsHttp => Some(Arc::new(AgentsHttpClient::new(cfg.clone()))),
        AgentBackendKind::Mcp => Some(Arc::new(LindleMcpClient::new(cfg.clone()))),
        AgentBackendKind::A2aPeer => Some(Arc::new(A2aPeerClient::new(cfg.clone()))),
        AgentBackendKind::MasHttp => Some(Arc::new(MasHttpClient::new(cfg.clone()))),
        AgentBackendKind::LocalOrchestrator => None, // wired after siblings connect
    }
}

pub async fn connect_backends(orch: &OrchestratorConfig) -> Result<AgentRegistry> {
    let mut connected: Vec<Arc<dyn AgentBackend>> = Vec::new();
    let mut orchestrators: Vec<AgentBackendConfig> = Vec::new();

    for cfg in &orch.backends {
        if cfg.kind == AgentBackendKind::LocalOrchestrator {
            orchestrators.push(cfg.clone());
            continue;
        }
        let Some(backend) = build_backend(cfg) else {
            continue;
        };
        match backend.ensure_ready().await {
            Ok(()) => connected.push(backend),
            Err(e) if cfg.required => bail!("required agent `{}` failed: {e}", cfg.id),
            Err(e) => tracing::warn!(id = %cfg.id, error = %e, "optional agent down"),
        }
    }

    // In-hub orchestrator talks to sibling agents only (clear sequence, no domain logic).
    for cfg in orchestrators {
        let siblings = AgentRegistry::new(connected.clone());
        let orch_agent = Arc::new(ProcurementOrchestrator::new(cfg.clone(), siblings));
        match orch_agent.ensure_ready().await {
            Ok(()) => connected.push(orch_agent),
            Err(e) if cfg.required => bail!("required agent `{}` failed: {e}", cfg.id),
            Err(e) => tracing::warn!(id = %cfg.id, error = %e, "optional agent down"),
        }
    }

    if connected.is_empty() {
        bail!(
            "no agents connected — set AGENTS_SERVICE_URL, COOP_MCP_URL / LINDLE_MCP_URL, COOP_PEERS_JSON, and/or MAS_BASE_URL"
        );
    }
    Ok(AgentRegistry::new(connected))
}

pub fn build_card(public_url: &str, orch: &OrchestratorConfig, auth: &IdentityAuth) -> AgentCard {
    let mut skills = Vec::new();
    for cfg in &orch.backends {
        for skill_id in &cfg.skills {
            if skills.iter().any(|s: &Skill| s.id == *skill_id) {
                continue;
            }
            skills.push(Skill {
                id: skill_id.clone(),
                name: skill_id.clone(),
                description: format!("via agent `{}`", cfg.id),
                scopes: Scope::for_skill(skill_id).into_iter().collect(),
            });
        }
    }
    AgentCard {
        name: "coop-gateway".into(),
        description: "Auth hub — route A2A to registered agent adapters.".into(),
        url: public_url.into(),
        version: "0.1.0".into(),
        skills,
        security: security_for_auth(auth.jwt_enabled(), auth.mtls_enabled()),
    }
}
