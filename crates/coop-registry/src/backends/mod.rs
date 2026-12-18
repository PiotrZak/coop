//! Env factories — each returns [`crate::backend::AgentBackendConfig`] for the hub registry.

mod fleets;
mod lindle;
mod mas;
mod peers;
mod procurement;
mod routes;

#[cfg(test)]
pub use fleets::demo_procurement_fleet;
pub use lindle::{agents_http_config, default_agent_routes, mcp_config, mcp_config_with_auth};
pub use mas::mas_config;
pub use peers::peer_config;
pub use procurement::procurement_orchestrator_from_env;

/// `1` / `true` → true; `0` / `false` → false; unset / other → `default`.
pub(crate) fn env_flag(var: &str, default: bool) -> bool {
    let Ok(raw) = std::env::var(var) else {
        return default;
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" => true,
        "0" | "false" => false,
        _ => default,
    }
}
