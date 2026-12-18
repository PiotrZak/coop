//! Pluggable AuthN lookups (in-memory or Redis Iris).

use anyhow::Result;
use async_trait::async_trait;
use coop_domain::Principal;

#[async_trait]
pub trait SharedSecretLookup: Send + Sync {
    async fn lookup(&self, token: &str) -> Result<Option<Principal>>;

    /// Directory map by canonical agent / principal id (JWT `sub` → Principal).
    /// Token role claims must not invent authority — use this after JWT validation.
    async fn by_agent_id(&self, agent_id: &str) -> Result<Option<Principal>> {
        let _ = agent_id;
        Ok(None)
    }
}

#[async_trait]
pub trait MtlsLookup: Send + Sync {
    async fn lookup_subject(&self, subject_or_cn: &str) -> Result<Option<Principal>>;
}
