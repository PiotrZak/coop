//! Redis Iris persistence for Coop auth + agents + fleets.

mod agents;
mod auth;
mod bootstrap;
mod client;
mod crypto;
mod fleets;
pub mod keys;
mod redis_lookup;
mod seed;

pub use bootstrap::{bootstrap, BootstrappedStore};
pub use client::{require_redis_from_env, resolve_redis_url_from_env, CoopStore, RedisConnectInfo};
pub use crypto::{hash_api_key, kek_from_env};
