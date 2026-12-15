//! First-boot seeding — Identity principals only (no agent/fleet env seed).

use crate::auth::AuthStore;
use crate::keys;
use crate::store::CoopStore;
use anyhow::Result;
use coop_identity::{ApiKeyDirectory, MtlsDirectory};
use redis::AsyncCommands;

impl CoopStore {
    pub async fn is_seeded(&self) -> Result<bool> {
        let mut conn = self.connectivity().manager();
        let n: isize = conn.exists(keys::seeded_marker()).await?;
        Ok(n == 1)
    }

    pub async fn mark_seeded(&self) -> Result<()> {
        let mut conn = self.connectivity().manager();
        let _: () = conn.set(keys::seeded_marker(), "1").await?;
        Ok(())
    }

    /// If Redis has no auth principals, seed demo Identity only.
    /// Agents/fleets are registered later via Identity-gated `POST /agents/connect`.
    pub async fn seed_if_empty(&self) -> Result<()> {
        let auth = self.auth();
        if self.is_seeded().await? || auth.principal_count().await? > 0 {
            tracing::info!("Redis already seeded — skipping");
            return Ok(());
        }

        tracing::info!("seeding Redis with demo Identity principals (no agent/fleet seed)");
        seed_demo_auth(&auth).await?;
        self.mark_seeded().await?;
        Ok(())
    }
}

async fn seed_demo_auth(auth: &AuthStore) -> Result<()> {
    for (key, principal) in ApiKeyDirectory::demo_entries() {
        auth.put_principal(&principal, "active").await?;
        auth.put_api_credential(&key, &principal.agent_id, "demo", "active")
            .await?;
    }
    for (subject, principal) in MtlsDirectory::demo_entries() {
        auth.put_principal(&principal, "active").await?;
        auth.put_mtls_binding(&subject, &principal.agent_id, "active")
            .await?;
    }
    Ok(())
}
