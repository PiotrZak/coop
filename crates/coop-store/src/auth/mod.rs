//! Auth persistence layer — principals + credentials under `coop:auth:*`.
//!
//! Credentials always link both ways:
//! - credential → `agent_id` (fast AuthN lookup)
//! - principal → SET of credential refs (`api:{hash}` / `mtls:{subject}`)

pub mod credentials;
mod principals;

pub use credentials::MintedApiKey;

use crate::connectivity::RedisConn;
use anyhow::Result;
use async_trait::async_trait;
use coop_domain::Principal;
use coop_identity::{MtlsLookup, SharedSecretLookup};
use redis::aio::ConnectionManager;

/// Redis-backed auth directory (SRP: identity data only).
#[derive(Clone)]
pub struct AuthStore {
    conn: ConnectionManager,
}

impl AuthStore {
    pub fn new(conn: &RedisConn) -> Self {
        Self {
            conn: conn.manager(),
        }
    }

    pub(crate) fn manager(&self) -> ConnectionManager {
        self.conn.clone()
    }
}

#[async_trait]
impl SharedSecretLookup for AuthStore {
    async fn lookup(&self, token: &str) -> Result<Option<Principal>> {
        self.resolve_api_key(token).await
    }

    async fn by_agent_id(&self, agent_id: &str) -> Result<Option<Principal>> {
        self.get_principal(agent_id).await
    }
}

#[async_trait]
impl MtlsLookup for AuthStore {
    async fn lookup_subject(&self, subject_or_cn: &str) -> Result<Option<Principal>> {
        self.resolve_mtls_subject(subject_or_cn).await
    }
}

pub(crate) fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
