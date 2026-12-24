//! Redis persistence for Coop — layered for single responsibility:
//!
//! - [`config`] — Redis store env (`COOP_REDIS_URL`, `COOP_SECRETS_KEK`, `COOP_REQUIRE_REDIS`)
//! - [`bootstrap`] — [`AppConfig`] then wire Redis / demo
//! - [`connectivity`] Redis · [`auth`] Identity · [`agents`]+[`fleets`] Registry
//! - [`results`] / [`runs`] / [`audit`] Hub artifacts · [`migrate`] schema 1→2

pub mod agents;
pub mod audit;
pub mod auth;
mod bootstrap;
pub mod config;
pub mod connectivity;
mod crypto;
pub mod fleets;
pub mod keys;
pub mod migrate;
pub mod results;
pub mod runs;
mod seed;
mod store;

pub use agents::AgentStore;
pub use audit::{AuditEvent, AuditStore};
pub use auth::{AuthStore, MintedApiKey};
pub use bootstrap::{bootstrap, bootstrap_with, AppConfig, BootstrappedStore};
pub use config::StoreConfig;
pub use connectivity::RedisConn;
pub use crypto::{generate_api_key, hash_api_key};
pub use fleets::FleetStore;
pub use migrate::{migrate_to_schema_2, MigrateReport};
pub use results::{ResultStore, StoredResult};
pub use runs::{RunStore, StoredRun};
pub use store::CoopStore;

pub(crate) fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
