//! Registry BC — skill→route catalogs + runtime registry config.
//!
//! Backends/fleets are registered via Identity-gated `POST /agents/connect` (or Redis).
//! Journey hop **recipes** live in `coop-recipes` (shared hop vocabulary).

pub mod backend;
mod backends;
mod registry;
pub mod skill_scope;

pub use backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
pub use backends::{agents_http_config, mas_config, mcp_config, peer_config};
pub use registry::RegistryConfig;
pub use skill_scope::for_skill;

#[cfg(test)]
pub use backends::demo_procurement_fleet;
