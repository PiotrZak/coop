//! Application layer — hub agent registry + fleets.

pub mod backend;
mod backends;
pub mod journey;
mod orchestrator;

pub use backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
pub use backends::{
    agents_http_config, demo_procurement_fleet, fleets_from_env, mcp_config, peer_config,
};
pub use journey::{
    event_names, events, next_event, resolve_sequence, stage_for, ResolvedSequence, SequenceHop,
};
pub use orchestrator::OrchestratorConfig;
