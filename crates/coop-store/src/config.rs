//! Env loading for the store — single responsibility: read config, nothing else.
//!
//! Redis-related vars (3):
//! - `COOP_REDIS_URL` (or `REDIS_URL`) — connection string (`redis://` local / `rediss://` Cloud)
//! - `COOP_SECRETS_KEK` — encrypts outbound agent secrets at rest
//! - `COOP_REQUIRE_REDIS` — refuse in-memory demo fallback when `1`

use anyhow::Result;

/// Store settings loaded from the process environment.
#[derive(Debug, Clone, Default)]
pub struct StoreConfig {
    /// Full Redis URL. Example local Docker: `redis://127.0.0.1:6379/0`
    pub redis_url: Option<String>,
    /// When true, bootstrap fails if `redis_url` is unset.
    pub require_redis: bool,
    /// Raw KEK material for AES-GCM of outbound adapter secrets (optional until seeding secrets).
    pub secrets_kek: Option<String>,
}

impl StoreConfig {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            redis_url: env_nonempty("COOP_REDIS_URL").or_else(|| env_nonempty("REDIS_URL")),
            require_redis: env_flag("COOP_REQUIRE_REDIS", false),
            secrets_kek: env_nonempty("COOP_SECRETS_KEK"),
        })
    }

    pub fn redis_configured(&self) -> bool {
        self.redis_url.is_some()
    }
}

pub(crate) fn env_nonempty(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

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
