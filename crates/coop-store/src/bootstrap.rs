//! Wire Redis Cloud / Iris into gateway auth + orchestrator config.

use crate::client::{require_redis_from_env, CoopStore};
use anyhow::{bail, Result};
use coop_application::OrchestratorConfig;
use coop_identity::{IdentityAuth, JwtAuth, MtlsDirectory};
use std::sync::Arc;

/// Result of connecting Iris (or falling back to in-memory demo when allowed).
pub struct BootstrappedStore {
    pub store: Option<Arc<CoopStore>>,
    pub auth: IdentityAuth,
    pub orch: OrchestratorConfig,
}

/// Load env orchestrator, connect Redis Cloud when configured, seed-if-empty, use Redis as SoT.
pub async fn bootstrap() -> Result<BootstrappedStore> {
    let env_orch = OrchestratorConfig::from_env()?;
    let require = require_redis_from_env();
    let store = CoopStore::from_env().await?;

    let Some(store) = store else {
        if require {
            bail!(
                "COOP_REQUIRE_REDIS=1 but Redis is not configured. Set COOP_REDIS_URL \
                 (rediss://… from Redis Cloud) or COOP_REDIS_HOST + COOP_REDIS_PASSWORD, \
                 plus COOP_SECRETS_KEK"
            );
        }
        tracing::warn!(
            "Redis unset — using in-memory demo auth (dev only). For production set \
             COOP_REDIS_URL=rediss://… and COOP_REQUIRE_REDIS=1"
        );
        let auth = IdentityAuth::from_env().await?;
        return Ok(BootstrappedStore {
            store: None,
            auth,
            orch: env_orch,
        });
    };

    let store = Arc::new(store);
    store.seed_if_empty(&env_orch).await?;

    let jwt = JwtAuth::from_env().await?;
    let mtls: Option<Arc<dyn coop_identity::MtlsLookup>> =
        if MtlsDirectory::mtls_proxy_headers_enabled() {
            tracing::info!("mTLS proxy-header AuthN enabled (Redis Iris bindings)");
            Some(store.clone() as Arc<dyn coop_identity::MtlsLookup>)
        } else {
            None
        };
    if jwt.is_some() {
        tracing::info!("OIDC/OAuth2 JWT AuthN enabled");
    }

    let auth = IdentityAuth::with_lookups(
        store.clone() as Arc<dyn coop_identity::SharedSecretLookup>,
        jwt,
        mtls,
    );

    let mut backends = store.list_agents().await?;
    if backends.is_empty() {
        tracing::warn!("Redis has no agents — falling back to env OrchestratorConfig backends");
        backends = env_orch.backends.clone();
    }

    let mut fleets = store.list_fleets().await?;
    if fleets.is_empty() {
        tracing::warn!("Redis has no fleets — falling back to env fleets");
        fleets = env_orch.fleets.clone();
    }

    let orch = OrchestratorConfig { backends, fleets };
    Ok(BootstrappedStore {
        store: Some(store),
        auth,
        orch,
    })
}
