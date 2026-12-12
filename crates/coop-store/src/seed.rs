//! First-boot seeding — uses auth / agents / fleets layers; does not own connectivity.

use crate::auth::AuthStore;
use crate::keys;
use crate::store::CoopStore;
use anyhow::{bail, Result};
use coop_application::OrchestratorConfig;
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

    /// First-boot only: demo auth + env agents/fleets.
    /// Skill catalog deltas after first boot are applied in `bootstrap` via
    /// [`coop_application::reconcile_backends`] — this method must stay empty-only.
    pub async fn seed_if_empty(&self, orch: &OrchestratorConfig) -> Result<()> {
        let auth = self.auth();
        if self.is_seeded().await? || auth.principal_count().await? > 0 {
            tracing::info!("Redis already seeded — skipping");
            return Ok(());
        }

        let needs_kek = orch.backends.iter().any(|b| !b.auth_secret.is_empty());
        if needs_kek && !self.has_secrets_kek() {
            bail!(
                "COOP_SECRETS_KEK is required to seed agent outbound secrets into Redis"
            );
        }

        tracing::info!("seeding Redis from demo auth + env orchestrator config");
        seed_demo_auth(&auth).await?;

        let agents = self.agents();
        for cfg in &orch.backends {
            agents.put_agent(cfg, true).await?;
        }

        let fleets = self.fleets();
        for fleet in &orch.fleets {
            fleets.put_fleet(fleet).await?;
        }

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
