//! Registry BC — skill→route catalogs + runtime registry config.
//!
//! Backends/fleets are registered via Identity-gated `POST /agents/connect` (or Redis).
//! Journey hop **recipes** live in `coop-recipes` (shared hop vocabulary).

pub mod agent_catalog;
pub mod backend;
mod backends;
mod registry;
pub mod skill_scope;

pub use agent_catalog::{reconcile_agent_routes, reconcile_backends};
pub use backend::{AgentBackendConfig, AgentBackendKind, AuthStyle, SkillRoute};
pub use backends::{
    agents_http_config, default_agent_routes, mas_config, mcp_config, mcp_config_with_auth,
    peer_config,
};
pub use registry::RegistryConfig;
pub use skill_scope::{for_skill, is_exa_read_skill};

#[cfg(test)]
pub use backends::demo_procurement_fleet;
