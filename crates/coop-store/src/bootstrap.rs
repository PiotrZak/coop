//! Composition root — wires config → connectivity → auth/agents/fleets.
//! Does not implement Redis ops or env parsing itself (SRP).

use crate::auth::AuthStore;
use crate::config::StoreConfig;
use crate::connectivity::RedisConn;
use crate::crypto::derive_kek;
use crate::store::CoopStore;
use anyhow::{bail, Result};
use coop_application::OrchestratorConfig;
use coop_identity::{IdentityAuth, JwtAuth, MtlsDirectory};
use std::sync::Arc;

/// Result of wiring Redis (or falling back to in-memory demo when allowed).
pub struct BootstrappedStore {
    pub store: Option<Arc<CoopStore>>,
    pub auth: IdentityAuth,
    pub orch: OrchestratorConfig,
}

/// Load env orchestrator + store config, connect Redis when configured, seed, prefer Redis as SoT.
pub async fn bootstrap() -> Result<BootstrappedStore> {
    let env_orch = OrchestratorConfig::from_env()?;
    let cfg = StoreConfig::from_env()?;

    let Some(url) = cfg.redis_url.clone() else {
        if cfg.require_redis {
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
        let auth = IdentityAuth::from_env().await?;
        return Ok(BootstrappedStore {
            store: None,
            auth,
            orch: env_orch,
        });
    };

    let conn = RedisConn::connect(&url).await?;
    let kek = match &cfg.secrets_kek {
        Some(raw) => Some(derive_kek(raw)?),
        None => None,
    };
    let store = Arc::new(CoopStore::new(conn, kek));
    store.seed_if_empty(&env_orch).await?;

    let auth_store = Arc::new(store.auth());
    let identity = build_identity_auth(auth_store).await?;

    let mut backends = store.agents().list_agents().await?;
    if backends.is_empty() {
        tracing::warn!("Redis has no agents — falling back to env OrchestratorConfig backends");
        backends = env_orch.backends.clone();
    }

    let mut fleets = store.fleets().list_fleets().await?;
    if fleets.is_empty() {
        tracing::warn!("Redis has no fleets — falling back to env fleets");
        fleets = env_orch.fleets.clone();
    }

    Ok(BootstrappedStore {
        store: Some(store),
        auth: identity,
        orch: OrchestratorConfig { backends, fleets },
    })
}

/// Build IdentityAuth from the auth layer only (not from CoopStore facade).
async fn build_identity_auth(auth_store: Arc<AuthStore>) -> Result<IdentityAuth> {
    let jwt = JwtAuth::from_env().await?;
    let mtls: Option<Arc<dyn coop_identity::MtlsLookup>> =
        if MtlsDirectory::mtls_proxy_headers_enabled() {
            tracing::info!("mTLS proxy-header AuthN enabled (Redis auth bindings)");
            Some(auth_store.clone() as Arc<dyn coop_identity::MtlsLookup>)
        } else {
            None
        };
    if jwt.is_some() {
        tracing::info!("OIDC/OAuth2 JWT AuthN enabled");
    }
    Ok(IdentityAuth::with_lookups(
        auth_store as Arc<dyn coop_identity::SharedSecretLookup>,
        jwt,
        mtls,
    ))
}
