//! Application layer — hub agent registry + fleets.

pub mod agent_catalog;
pub mod backend;
mod backends;
pub mod journey;
mod orchestrator;

pub use agent_catalog::{reconcile_agent_routes, reconcile_backends};
pub use backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
pub use backends::{
    agents_http_config, default_agent_routes, demo_procurement_fleet, fleets_from_env, mcp_config,
    peer_config,
};
pub use journey::{
    event_names, events, next_event, resolve_sequence, stage_for, ResolvedSequence, SequenceHop,
};
pub use orchestrator::OrchestratorConfig;
