//! Redis connectivity only — connect, ping, hand out a connection manager.
//! Does not load env, seed data, or know about auth/agents.

use anyhow::{bail, Context, Result};
use redis::aio::ConnectionManager;
use redis::Client;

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
