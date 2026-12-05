//! Redis Cloud / Iris connection.
//!
//! Supports:
//! - Full URL: `COOP_REDIS_URL` or `REDIS_URL` (`rediss://` for TLS — required by Redis Cloud)
//! - Pieces: `COOP_REDIS_HOST` + `COOP_REDIS_PASSWORD` (+ optional user/port/db/tls)

use anyhow::{bail, Context, Result};
use redis::aio::ConnectionManager;
use redis::Client;

#[derive(Clone)]
pub struct CoopStore {
    pub(crate) conn: ConnectionManager,
}

#[derive(Debug, Clone)]
pub struct RedisConnectInfo {
    /// Sanitized for logs (password redacted).
    pub display: String,
    pub url: String,
    pub tls: bool,
}

impl CoopStore {
    /// Resolve connection from env. `Ok(None)` only when Redis is intentionally unset.
    pub async fn from_env() -> Result<Option<Self>> {
        let Some(info) = resolve_redis_url_from_env()? else {
            return Ok(None);
        };
        Ok(Some(Self::connect_info(&info).await?))
    }

    pub async fn connect(url: &str) -> Result<Self> {
        let info = RedisConnectInfo {
            display: redact_url(url),
            tls: url.starts_with("rediss://"),
            url: url.to_string(),
        };
        Self::connect_info(&info).await
    }

    async fn connect_info(info: &RedisConnectInfo) -> Result<Self> {
        if info.tls {
            tracing::info!(target = %info.display, "connecting to Redis Cloud (TLS)");
        } else {
            tracing::warn!(
                target = %info.display,
                "connecting to Redis without TLS — Redis Cloud requires rediss:// (TLS)"
            );
        }

        let client = Client::open(info.url.as_str()).context("parse Redis URL")?;
        let mut conn = ConnectionManager::new(client)
            .await
            .with_context(|| format!("connect Redis at {}", info.display))?;

        // Prove auth + network before continuing bootstrap.
        let pong: String = redis::cmd("PING")
            .query_async(&mut conn)
            .await
            .context("Redis PING failed (check host/password/TLS / allowlist your IP)")?;
        if !pong.eq_ignore_ascii_case("PONG") {
            bail!("unexpected Redis PING reply: {pong}");
        }

        tracing::info!(target = %info.display, "connected to Redis Cloud / Iris");
        Ok(Self { conn })
    }

    pub(crate) fn conn(&self) -> ConnectionManager {
        self.conn.clone()
    }

    /// Lightweight liveness for ops.
    pub async fn ping(&self) -> Result<()> {
        let mut conn = self.conn();
        let _: String = redis::cmd("PING")
            .query_async(&mut conn)
            .await
            .context("Redis ping")?;
        Ok(())
    }
}

/// Build Redis URL from env, or `None` if unset.
pub fn resolve_redis_url_from_env() -> Result<Option<RedisConnectInfo>> {
    if let Some(url) = env_nonempty("COOP_REDIS_URL").or_else(|| env_nonempty("REDIS_URL")) {
        let tls = url.starts_with("rediss://");
        return Ok(Some(RedisConnectInfo {
            display: redact_url(&url),
            url,
            tls,
        }));
    }

    let Some(host) = env_nonempty("COOP_REDIS_HOST") else {
        return Ok(None);
    };

    let port = env_nonempty("COOP_REDIS_PORT").unwrap_or_else(|| "6379".into());
    let username = env_nonempty("COOP_REDIS_USERNAME").unwrap_or_else(|| "default".into());
    let password = env_nonempty("COOP_REDIS_PASSWORD").ok_or_else(|| {
        anyhow::anyhow!("COOP_REDIS_HOST set but COOP_REDIS_PASSWORD missing (Redis Cloud needs both)")
    })?;
    let db = env_nonempty("COOP_REDIS_DB").unwrap_or_else(|| "0".into());

    // Redis Cloud always uses TLS in production; default on when using host pieces.
    let tls = env_flag("COOP_REDIS_TLS", true);
    let scheme = if tls { "rediss" } else { "redis" };

    let user_enc = urlencoding::encode(&username);
    let pass_enc = urlencoding::encode(&password);
    let url = format!("{scheme}://{user_enc}:{pass_enc}@{host}:{port}/{db}");
    let display = format!("{scheme}://{username}:***@{host}:{port}/{db}");

    Ok(Some(RedisConnectInfo { display, url, tls }))
}

/// Production should set `COOP_REQUIRE_REDIS=1` so Coop never boots with in-memory demo auth.
pub fn require_redis_from_env() -> bool {
    env_flag("COOP_REQUIRE_REDIS", false)
}

fn env_nonempty(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_flag(var: &str, default: bool) -> bool {
    match std::env::var(var) {
        Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

fn redact_url(url: &str) -> String {
    // rediss://user:pass@host:port/db → rediss://user:***@host:port/db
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
