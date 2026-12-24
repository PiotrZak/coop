//! Env factories — each returns [`crate::backend::AgentBackendConfig`] for the hub registry.

mod fleets;
mod lindle;
mod mas;
mod peers;
mod routes;

#[cfg(test)]
pub use fleets::demo_procurement_fleet;
pub use lindle::{agents_http_config, default_agent_routes, mcp_config, mcp_config_with_auth};
pub use mas::mas_config;
pub use peers::peer_config;
