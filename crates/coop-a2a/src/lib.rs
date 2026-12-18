//! Auth hub over registered [`AgentBackend`] adapters.

// Axum helpers return `Result<T, Response>`; Response is intentionally large.
#![allow(clippy::result_large_err)]

pub mod adapters;
pub mod agent_backend;
pub mod auth_audit;
pub mod card;
pub mod client;
pub mod connect;
pub mod http;
pub mod http_base;
pub mod hub;
pub mod models;
pub mod observability;
pub mod peer;
pub mod registry_http;
pub mod temporal_fleet;

pub use adapters::demo::procurement;
pub use adapters::lindle;
pub use adapters::mas;
pub use adapters::mcp;

pub use agent_backend::{AgentBackend, AgentRegistry};
pub use card::{AgentCapabilities, AgentCard, AgentExtension, McpBinding};
pub use client::A2aClient;
pub use hub::{AuthContext, HubError, HubService};
pub use models::*;
