//! Composition root — one env config, then wire Redis (or demo fallback).

use crate::crypto::derive_kek;
use crate::store::{CoopStore, RedisConn, StoreConfig};
use anyhow::{Context, Result};
use coop_identity::{IdentityAuth, JwtAuth};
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

/// Wired runtime: Redis store + auth + effective registry.
pub struct BootstrappedStore {
    pub store: Arc<CoopStore>,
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

    let url = store_cfg.redis_url.context(
        "COOP_REDIS_URL (or REDIS_URL) is required; \
         start Redis or set a rediss:// URL (plus COOP_SECRETS_KEK for agent secrets)",
    )?;

    let conn = RedisConn::connect(&url).await?;
    let kek = store_cfg
        .secrets_kek
        .as_ref()
        .map(|raw| derive_kek(raw))
        .transpose()?;
    let store = Arc::new(CoopStore::new(conn, kek).with_result_ttl(store_cfg.result_ttl_secs));
    let jwt = jwt_from_env()?;
    if jwt.is_some() {
        tracing::info!(
            "JWT AuthN enabled (COOP_JWT_ISSUER / COOP_JWT_AUDIENCE / COOP_JWT_HS256_SECRET)"
        );
    }
    let auth = IdentityAuth::with_lookups(store.clone(), jwt, None);

    let mut backends = store.list_agents().await?;
    if !backends.is_empty() {
        persist_reconciled_agent_routes(store.as_ref(), &mut backends).await?;
    }
    let fleets = store.list_fleets().await?;

    let mut registry = env_registry;
    for b in backends {
        if !registry.backends.iter().any(|x| x.id == b.id) {
            registry.push(b);
        }
    }
    registry.fleets = fleets;

    if registry.backends.is_empty() {
        tracing::info!("no connected agents in Redis — POST /agents/connect (Identity-gated)");
    }

    Ok(BootstrappedStore {
        store,
        auth,
        registry,
    })
}

/// Optional HS256 JWT AuthN from env (grants `Medium` assurance for OAuth2/OIDC tokens).
/// Requires all three of `COOP_JWT_ISSUER`, `COOP_JWT_AUDIENCE`, `COOP_JWT_HS256_SECRET`.
fn jwt_from_env() -> Result<Option<JwtAuth>> {
    let issuer = non_empty_env("COOP_JWT_ISSUER");
    let audience = non_empty_env("COOP_JWT_AUDIENCE");
    let secret = non_empty_env("COOP_JWT_HS256_SECRET");
    match (issuer, audience, secret) {
        (None, None, None) => Ok(None),
        (Some(iss), Some(aud), Some(sec)) => Ok(Some(JwtAuth::hs256(iss, aud, sec.as_bytes()))),
        _ => anyhow::bail!(
            "partial JWT config: set all of COOP_JWT_ISSUER, COOP_JWT_AUDIENCE, and COOP_JWT_HS256_SECRET"
        ),
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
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
            .put_agent(&routes_only, true)
            .await
            .with_context(|| format!("persist reconciled routes for `{id}`"))?;
        tracing::info!(agent_id = %id, "reconciled agent skill routes from catalog");
    }
    Ok(())
}
