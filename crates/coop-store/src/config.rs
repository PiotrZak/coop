//! Env loading for the Redis store (infra only).
//!
//! - `COOP_REDIS_URL` / `REDIS_URL`
//! - `COOP_SECRETS_KEK`
//! - `COOP_REQUIRE_REDIS`
//! - `COOP_RESULT_TTL_SECS` (optional TTL on `coop:result:*`)

use anyhow::Result;

#[derive(Debug, Clone, Default)]
pub struct StoreConfig {
    pub redis_url: Option<String>,
    pub require_redis: bool,
    pub secrets_kek: Option<String>,
    pub result_ttl_secs: Option<u64>,
}

impl StoreConfig {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            redis_url: env_nonempty("COOP_REDIS_URL").or_else(|| env_nonempty("REDIS_URL")),
            require_redis: env_flag("COOP_REQUIRE_REDIS", false),
            secrets_kek: env_nonempty("COOP_SECRETS_KEK"),
            result_ttl_secs: env_nonempty("COOP_RESULT_TTL_SECS").and_then(|s| s.parse().ok()),
        })
    }
}

pub(crate) fn env_nonempty(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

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
