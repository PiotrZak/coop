//! Composition root — one env config, then wire Redis (or demo fallback).

use crate::config::StoreConfig;
use crate::connectivity::RedisConn;
use crate::crypto::derive_kek;
use crate::store::CoopStore;
use anyhow::{bail, Context, Result};
use coop_identity::{IdentityAuth, MtlsDirectory, MtlsLookup};
use coop_registry::{default_agent_routes, reconcile_backends, AgentBackendConfig, RegistryConfig};
use std::sync::Arc;

/// Nested env config: store (infra) + registry (optional sequencer only).
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub store: StoreConfig,
    pub registry: RegistryConfig,
}

impl AppConfig {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            store: StoreConfig::from_env()?,
            registry: RegistryConfig::from_env()?,
        })
    }
}

/// Wired runtime: optional Redis + auth + effective registry.
pub struct BootstrappedStore {
    pub store: Option<Arc<CoopStore>>,
    pub auth: IdentityAuth,
    pub registry: RegistryConfig,
}

pub async fn bootstrap() -> Result<BootstrappedStore> {
    bootstrap_with(AppConfig::from_env()?).await
}

pub async fn bootstrap_with(cfg: AppConfig) -> Result<BootstrappedStore> {
    let AppConfig {
        store: store_cfg,
        registry: env_registry,
    } = cfg;

    let Some(url) = store_cfg.redis_url.clone() else {
        if store_cfg.require_redis {
            bail!(
                "COOP_REQUIRE_REDIS=1 but COOP_REDIS_URL (or REDIS_URL) is unset. \
                 Start Docker Redis (`docker compose up -d redis`) or set a Redis Cloud rediss:// URL, \
                 plus COOP_SECRETS_KEK when connecting agents with secrets"
            );
        }
        tracing::warn!(
            "Redis unset — using in-memory demo auth (dev only). \
             Register backends via POST /agents/connect. \
             Set COOP_REDIS_URL=redis://127.0.0.1:6379/0 and optionally COOP_REQUIRE_REDIS=1"
        );
        return Ok(BootstrappedStore {
            store: None,
            auth: IdentityAuth::from_env().await?,
            registry: env_registry,
        });
    };

    let conn = RedisConn::connect(&url).await?;
    let kek = store_cfg
        .secrets_kek
        .as_ref()
        .map(|raw| derive_kek(raw))
        .transpose()?;
    let store = Arc::new(CoopStore::new(conn, kek).with_result_ttl(store_cfg.result_ttl_secs));
    match crate::migrate::migrate_to_schema_2(store.connectivity()).await {
        Ok(r) if r.schema_set => tracing::info!(
            fleets = r.fleets,
            grants = r.grants,
            skills = r.skills,
            "Redis schema migrated to {}",
            crate::keys::SCHEMA_VERSION
        ),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "Redis schema migrate skipped"),
    }
    store.seed_if_empty().await?;
    match store.agents().migrate_skills_under_agents().await {
        Ok(n) if n > 0 => {
            tracing::info!(
                migrated = n,
                "moved agent skills_json → coop:agent:{{id}}:skills"
            )
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "agent skills migrate skipped"),
    }

    let auth_store = Arc::new(store.auth());
    let mtls = MtlsDirectory::mtls_proxy_headers_enabled()
        .then(|| auth_store.clone() as Arc<dyn MtlsLookup>);
    let auth = IdentityAuth::from_lookups_env(auth_store, mtls).await?;

    let mut backends = store.agents().list_agents().await?;
    if !backends.is_empty() {
        persist_reconciled_agent_routes(store.as_ref(), &mut backends).await?;
    }
    let fleets = store.fleets().list_fleets().await?;

    let mut registry = env_registry;
    for b in backends {
        if !registry.backends.iter().any(|x| x.id == b.id) {
            registry.push(b);
        }
    }
    registry.fleets = fleets;

    if registry
        .backends
        .iter()
        .all(|b| b.kind == coop_registry::AgentBackendKind::LocalOrchestrator)
    {
        tracing::info!("no connected agents in Redis — POST /agents/connect (Identity-gated)");
    }

    Ok(BootstrappedStore {
        store: Some(store),
        auth,
        registry,
    })
}

/// Merge code skill catalog into persisted AgentsHttp entries.
async fn persist_reconciled_agent_routes(
    store: &CoopStore,
    backends: &mut [AgentBackendConfig],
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
