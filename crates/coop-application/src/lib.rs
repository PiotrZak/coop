//! Registry BC — hub agent registry seed + skill→route catalogs.
//!
//! Journey hop **recipes** live in Process BC (`coop_temporal::journey`).
//! Do not reintroduce multi-hop tables here.

pub mod backend;
mod backends;
mod orchestrator;

pub use backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
pub use backends::{
    agents_http_config, demo_procurement_fleet, fleets_from_env, mcp_config, peer_config,
};
/// Env/bootstrap seed for adapters + fleets (Registry BC). Prefer this name over “orchestrator config”.
pub type RegistrySeed = OrchestratorConfig;
pub use orchestrator::OrchestratorConfig;
