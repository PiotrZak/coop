//! Redis store configuration, connectivity, and `CoopStore` handle.

use anyhow::{bail, Context, Result};
use redis::aio::ConnectionManager;
use redis::Client;

/// Env loading for the Redis store (`COOP_REDIS_URL` / `REDIS_URL`,
/// `COOP_SECRETS_KEK`, `COOP_SEED_DEMO`, `COOP_RESULT_TTL_SECS`).
#[derive(Debug, Clone, Default)]
pub struct StoreConfig {
    pub redis_url: Option<String>,
    pub seed_demo: bool,
    pub secrets_kek: Option<String>,
    pub result_ttl_secs: Option<u64>,
}

impl StoreConfig {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            redis_url: env_nonempty("COOP_REDIS_URL").or_else(|| env_nonempty("REDIS_URL")),
            seed_demo: env_flag("COOP_SEED_DEMO", false),
            secrets_kek: env_nonempty("COOP_SECRETS_KEK"),
            result_ttl_secs: env_nonempty("COOP_RESULT_TTL_SECS").and_then(|s| s.parse().ok()),
        })
    }
}

fn env_nonempty(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_flag(var: &str, default: bool) -> bool {
    let Ok(raw) = std::env::var(var) else {
        return default;
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" => true,
        "0" | "false" => false,
        _ => default,
    }
}

/// Live Redis connection (local Docker or Redis Cloud).
#[derive(Clone)]
pub struct RedisConn {
    manager: ConnectionManager,
    /// Password-redacted URL for logs.
    pub endpoint: String,
    pub tls: bool,
}

impl RedisConn {
    pub async fn connect(url: &str) -> Result<Self> {
        let endpoint = redact_url(url);
        let tls = url.starts_with("rediss://");
        if tls {
            tracing::info!(endpoint = %endpoint, "connecting to Redis (TLS)");
        } else {
            tracing::info!(endpoint = %endpoint, "connecting to Redis");
        }

        let client = Client::open(url).context("parse Redis URL")?;
        let mut manager = ConnectionManager::new(client)
            .await
            .with_context(|| format!("connect Redis at {endpoint}"))?;

        let pong: String = redis::cmd("PING")
            .query_async(&mut manager)
            .await
            .context("Redis PING failed (is Docker Redis up? check URL / TLS / password)")?;
        if !pong.eq_ignore_ascii_case("PONG") {
            bail!("unexpected Redis PING reply: {pong}");
        }

        tracing::info!(endpoint = %endpoint, "Redis connected");
        Ok(Self {
            manager,
            endpoint,
            tls,
        })
    }

    pub fn manager(&self) -> ConnectionManager {
        self.manager.clone()
    }

    pub async fn ping(&self) -> Result<()> {
        let mut conn = self.manager();
        let _: String = redis::cmd("PING")
            .query_async(&mut conn)
            .await
            .context("Redis ping")?;
        Ok(())
    }
}

fn redact_url(url: &str) -> String {
    if let Some((scheme_and_user, rest)) = url.split_once('@') {
        if let Some((scheme, userinfo)) = scheme_and_user.split_once("://") {
            if let Some((user, _)) = userinfo.split_once(':') {
                return format!("{scheme}://{user}:***@{rest}");
            }
            return format!("{scheme}://***@{rest}");
        }
    }
    url.to_string()
}

/// Top-level Redis handle.
#[derive(Clone)]
pub struct CoopStore {
    conn: RedisConn,
    kek: Option<[u8; 32]>,
    result_ttl_secs: Option<u64>,
}

impl CoopStore {
    pub fn new(conn: RedisConn, kek: Option<[u8; 32]>) -> Self {
        Self {
            conn,
            kek,
            result_ttl_secs: None,
        }
    }

    pub fn with_result_ttl(mut self, ttl_secs: Option<u64>) -> Self {
        self.result_ttl_secs = ttl_secs;
        self
    }

    pub fn connectivity(&self) -> &RedisConn {
        &self.conn
    }

    pub(crate) fn manager(&self) -> ConnectionManager {
        self.conn.manager()
    }

    pub(crate) fn kek(&self) -> Option<[u8; 32]> {
        self.kek
    }

    pub(crate) fn result_ttl_secs(&self) -> Option<u64> {
        self.result_ttl_secs
    }
}
