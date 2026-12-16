//! Composition root — one env config, then wire Redis (or demo fallback).

use crate::config::StoreConfig;
use crate::connectivity::RedisConn;
use crate::crypto::derive_kek;
use crate::store::CoopStore;
use anyhow::{bail, Context, Result};
use coop_application::{
    default_agent_routes, reconcile_backends, OrchestratorConfig,
};
use coop_identity::{IdentityAuth, MtlsDirectory, MtlsLookup};
use std::sync::Arc;

/// Nested env config: store (infra) + orch (registry seed). Not inheritance.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub store: StoreConfig,
    pub orch: OrchestratorConfig,
}

impl AppConfig {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            store: StoreConfig::from_env()?,
            orch: OrchestratorConfig::from_env()?,
        })
    }
}

/// Wired runtime: optional Redis + auth + effective orchestrator.
pub struct BootstrappedStore {
    pub store: Option<Arc<CoopStore>>,
    pub auth: IdentityAuth,
    pub orch: OrchestratorConfig,
}

pub async fn bootstrap() -> Result<BootstrappedStore> {
    bootstrap_with(AppConfig::from_env()?).await
}

pub async fn bootstrap_with(cfg: AppConfig) -> Result<BootstrappedStore> {
    let AppConfig {
        store: store_cfg,
        orch: env_orch,
    } = cfg;

    let Some(url) = store_cfg.redis_url.clone() else {
        if store_cfg.require_redis {
            bail!(
                "COOP_REQUIRE_REDIS=1 but COOP_REDIS_URL (or REDIS_URL) is unset. \
                 Start Docker Redis (`docker compose up -d redis`) or set a Redis Cloud rediss:// URL, \
                 plus COOP_SECRETS_KEK when seeding agent secrets"
            );
        }
        tracing::warn!(
            "Redis unset — using in-memory demo auth (dev only). \
             Set COOP_REDIS_URL=redis://127.0.0.1:6379/0 and optionally COOP_REQUIRE_REDIS=1"
        );
        return Ok(BootstrappedStore {
            store: None,
            auth: IdentityAuth::from_env().await?,
            orch: env_orch,
        });
    };

    let conn = RedisConn::connect(&url).await?;
    let kek = store_cfg
        .secrets_kek
        .as_ref()
        .map(|raw| derive_kek(raw))
        .transpose()?;
    let store = Arc::new(CoopStore::new(conn, kek));
    store.seed_if_empty(&env_orch).await?;

    let auth_store = Arc::new(store.auth());
    let mtls = MtlsDirectory::mtls_proxy_headers_enabled()
        .then(|| auth_store.clone() as Arc<dyn MtlsLookup>);
    let auth = IdentityAuth::from_lookups_env(auth_store, mtls).await?;

    let mut backends = store.agents().list_agents().await?;
    if backends.is_empty() {
        tracing::warn!("Redis has no agents — falling back to env OrchestratorConfig backends");
        backends = env_orch.backends.clone();
    } else {
        // Persist catalog deltas so Redis never stays stuck without new skills
        // (e.g. prepilot.plan added after first seed_if_empty).
        persist_reconciled_agent_routes(store.as_ref(), &mut backends).await?;
    }

    let mut fleets = store.fleets().list_fleets().await?;
    if fleets.is_empty() {
        tracing::warn!("Redis has no fleets — falling back to env fleets");
        fleets = env_orch.fleets.clone();
    }

    Ok(BootstrappedStore {
        store: Some(store),
        auth,
        orch: OrchestratorConfig { backends, fleets },
    })
}

/// Application use-case: merge code skill catalog into Redis AgentsHttp entries.
async fn persist_reconciled_agent_routes(
    store: &CoopStore,
    backends: &mut [coop_application::AgentBackendConfig],
) -> Result<()> {
    let catalog = default_agent_routes();
    let updated = reconcile_backends(backends, &catalog);
    for id in &updated {
        let cfg = backends
            .iter()
            .find(|b| b.id == *id)
            .context("reconciled agent missing from backends")?;
        // Do not re-write secrets — routes/skills only.
        let mut routes_only = cfg.clone();
        routes_only.auth_secret.clear();
        store
            .agents()
            .put_agent(&routes_only, true)
            .await
            .with_context(|| format!("persist reconciled routes for `{id}`"))?;
        tracing::info!(agent_id = %id, "reconciled agent skill routes from catalog");
    }
    Ok(())
}
