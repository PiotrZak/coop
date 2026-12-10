//! Redis persistence for Coop — layered for single responsibility:
//!
//! - [`config`] — env loading (`COOP_REDIS_URL`, `COOP_SECRETS_KEK`, `COOP_REQUIRE_REDIS`)
//! - [`connectivity`] — connect / ping only
//! - [`auth`] — principals + credentials under `coop:auth:*`
//! - [`agents`] / [`fleets`] — registry layers
//! - [`bootstrap`] — composition root only

pub mod agents;
pub mod auth;
mod bootstrap;
pub mod config;
pub mod connectivity;
mod crypto;
pub mod fleets;
pub mod keys;
mod seed;
mod store;

pub use agents::AgentStore;
pub use auth::AuthStore;
pub use bootstrap::{bootstrap, BootstrappedStore};
pub use config::StoreConfig;
pub use connectivity::RedisConn;
pub use crypto::hash_api_key;
pub use fleets::FleetStore;
pub use store::CoopStore;
