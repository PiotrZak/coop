//! Seed Redis Iris from demo auth + env-derived orchestrator config when empty.

use crate::client::CoopStore;
use crate::crypto::try_kek_from_env;
use crate::keys;
use anyhow::{bail, Result};
use coop_application::OrchestratorConfig;
use coop_identity::{ApiKeyDirectory, MtlsDirectory};
use redis::AsyncCommands;

impl CoopStore {
    pub async fn is_seeded(&self) -> Result<bool> {
        let mut conn = self.conn();
        let n: isize = conn.exists(keys::seeded_marker()).await?;
        Ok(n == 1)
    }

    pub async fn mark_seeded(&self) -> Result<()> {
        let mut conn = self.conn();
        let _: () = conn.set(keys::seeded_marker(), "1").await?;
        Ok(())
    }

    /// If Iris has no principals, seed demo auth + env agents/fleets.
    /// Requires `COOP_SECRETS_KEK` when any backend has a non-empty outbound secret.
    pub async fn seed_if_empty(&self, orch: &OrchestratorConfig) -> Result<()> {
        if self.is_seeded().await? || self.principal_count().await? > 0 {
            tracing::info!("Redis Iris already seeded — skipping");
            return Ok(());
        }

        let needs_kek = orch.backends.iter().any(|b| !b.auth_secret.is_empty());
        if needs_kek && try_kek_from_env().is_none() {
            bail!(
                "COOP_SECRETS_KEK is required to seed agent outbound secrets into Redis Iris"
            );
        }

        tracing::info!("seeding Redis Iris from demo auth + env orchestrator config");
        self.seed_demo_auth().await?;
        for cfg in &orch.backends {
            self.put_agent(cfg, true).await?;
        }
        for fleet in &orch.fleets {
            self.put_fleet(fleet).await?;
        }
        self.mark_seeded().await?;
        Ok(())
    }

    pub async fn seed_demo_auth(&self) -> Result<()> {
        for (key, principal) in ApiKeyDirectory::demo_entries() {
            self.put_principal(&principal, "active").await?;
            self.put_api_credential(&key, &principal.agent_id, "demo", "active")
                .await?;
        }
        for (subject, principal) in MtlsDirectory::demo_entries() {
            self.put_principal(&principal, "active").await?;
            self.put_mtls_binding(&subject, &principal.agent_id, "active")
                .await?;
        }
        Ok(())
    }
}
