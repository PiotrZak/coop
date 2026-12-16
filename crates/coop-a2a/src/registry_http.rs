//! Connect adapters + build Agent Card.

use crate::adapters::demo::procurement::ProcurementOrchestrator;
use crate::adapters::lindle::AgentsHttpClient;
use crate::adapters::mas::MasHttpClient;
use crate::adapters::mcp::McpClient;
use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::card::{security_for_auth, AgentCapabilities, AgentCard, McpBinding, Skill};
use crate::peer::A2aPeerClient;
use anyhow::Result;
use coop_identity::IdentityAuth;
use coop_registry::{AgentBackendConfig, AgentBackendKind, RegistryConfig};
use std::sync::Arc;

pub fn mcp_bindings_from_registry(registry: &RegistryConfig) -> Vec<McpBinding> {
    registry
        .backends
        .iter()
        .filter(|b| b.kind == AgentBackendKind::Mcp)
        .map(|b| McpBinding::from_backend(&b.id, &b.base_url))
        .collect()
}

pub fn build_backend(cfg: &AgentBackendConfig) -> Option<Arc<dyn AgentBackend>> {
    match cfg.kind {
        AgentBackendKind::AgentsHttp => Some(Arc::new(AgentsHttpClient::new(cfg.clone()))),
        AgentBackendKind::Mcp => Some(Arc::new(McpClient::new(cfg.clone()))),
        AgentBackendKind::A2aPeer => Some(Arc::new(A2aPeerClient::new(cfg.clone()))),
        AgentBackendKind::MasHttp => Some(Arc::new(MasHttpClient::new(cfg.clone()))),
        AgentBackendKind::LocalOrchestrator => None,
    }
}

/// Wire backends from Redis/connect config. Empty OK — use Identity-gated `POST /agents/connect`.
///
/// Boot must not exit if an upstream is down (Cloud Run / connect-first): health failures
/// are warnings; adapters are still registered so the gateway can listen. Use `GET /ready`
/// (or request-time errors) to observe upstream health. `required` is ignored at boot.
pub async fn connect_backends(registry: &RegistryConfig) -> Result<AgentRegistry> {
    let mut connected = Vec::new();
    let mut orchestrators = Vec::new();

    for cfg in &registry.backends {
        if cfg.kind == AgentBackendKind::LocalOrchestrator {
            orchestrators.push(cfg.clone());
            continue;
        }
        let Some(backend) = build_backend(cfg) else {
            continue;
        };
        if let Err(e) = backend.ensure_ready().await {
            tracing::warn!(
                id = %cfg.id,
                required = cfg.required,
                error = %e,
                "agent not ready at boot — registering anyway (gateway still starts)"
            );
        }
        connected.push(backend);
    }

    let registry = AgentRegistry::new(connected);
    for cfg in orchestrators {
        let orch_agent = Arc::new(ProcurementOrchestrator::new(cfg.clone(), registry.clone()));
        if let Err(e) = orch_agent.ensure_ready().await {
            tracing::warn!(
                id = %cfg.id,
                required = cfg.required,
                error = %e,
                "orchestrator not ready at boot — registering anyway"
            );
        }
        registry.upsert(orch_agent);
    }

    if registry.is_empty() {
        tracing::warn!(
            "no agents yet — POST /agents/connect with gateway-service-key (or Admin/OIDC/mTLS)"
        );
    }
    Ok(registry)
}

pub fn build_card(
    public_url: &str,
    agents: &AgentRegistry,
    auth: &IdentityAuth,
    mcp: &[McpBinding],
) -> AgentCard {
    AgentCard {
        name: "coop-gateway".into(),
        description: "Auth hub — route A2A to registered agent adapters.".into(),
        url: public_url.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        skills: agents
            .skill_catalog()
            .into_iter()
            .map(|(id, via)| Skill {
                name: id.clone(),
                description: format!("via agent `{via}`"),
                scopes: coop_registry::for_skill(&id).into_iter().collect(),
                id,
            })
            .collect(),
        security: security_for_auth(auth.jwt_enabled(), auth.mtls_enabled()),
        capabilities: AgentCapabilities {
            extensions: mcp.iter().map(McpBinding::to_extension).collect(),
        },
    }
}
