//! Redis persistence for Coop — layered for single responsibility:
//!
//! - [`config`] — Redis store env (`COOP_REDIS_URL`, `COOP_SECRETS_KEK`, `COOP_REQUIRE_REDIS`)
//! - [`bootstrap`] — [`AppConfig`] (store + `registry: RegistryConfig`) then wire Redis / demo
//! - [`connectivity`] Redis · [`auth`] Identity · [`agents`]+[`fleets`] Registry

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
pub use auth::{AuthStore, MintedApiKey};
pub use bootstrap::{bootstrap, bootstrap_with, AppConfig, BootstrappedStore};
pub use config::StoreConfig;
pub use connectivity::RedisConn;
pub use crypto::{generate_api_key, hash_api_key};
pub use fleets::FleetStore;
pub use store::CoopStore;
