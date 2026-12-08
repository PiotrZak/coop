//! Env factories — each returns [`crate::backend::AgentBackendConfig`] for the hub registry.

mod fleets;
mod lindle;
mod mas;
mod peers;
mod procurement;
mod routes;

pub use fleets::{demo_procurement_fleet, fleets_from_env};
pub use lindle::{agents_http_config, lindle_mcp_from_env, lindle_orleans_from_env, mcp_config};
pub use mas::mas_from_env;
pub use peers::{peer_config, peers_from_env};
pub use procurement::procurement_orchestrator_from_env;

use anyhow::{bail, Context, Result};

pub(crate) fn url_secret(url_var: &str, secret_var: &str) -> Result<Option<(String, String)>> {
    let Some(url) = env_nonempty(url_var) else {
        return Ok(None);
    };
    let url = url.trim_end_matches('/').to_string();
    let secret = std::env::var(secret_var)
        .with_context(|| format!("{url_var} set but {secret_var} missing"))?;
    if secret.trim().is_empty() {
        bail!("{secret_var} must not be empty");
    }
    Ok(Some((url, secret.trim().to_string())))
}

pub(crate) fn env_nonempty(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `1`/`true`/`yes`/`on` → true; `0`/`false`/`no`/`off` → false; unset → `default`.
pub(crate) fn env_flag(var: &str, default: bool) -> bool {
    match std::env::var(var) {
        Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}
