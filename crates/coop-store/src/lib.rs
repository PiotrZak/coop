//! Redis persistence for Coop.

pub mod agents;
pub mod auth;
mod bootstrap;
mod crypto;
pub mod fleets;
pub mod graphs;
pub mod keys;
pub mod records;
mod store;

pub use auth::MintedApiKey;
pub use bootstrap::{bootstrap, bootstrap_with, AppConfig, BootstrappedStore};
pub use crypto::{generate_api_key, hash_api_key};
pub use records::{AuditEvent, StoredResult, StoredRun};
pub use store::{CoopStore, RedisConn, StoreConfig};

pub(crate) fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
