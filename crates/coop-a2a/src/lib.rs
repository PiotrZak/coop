//! Auth hub over registered [`AgentBackend`] adapters.

pub mod agent_backend;
pub mod card;
pub mod client;
pub mod connect;
pub mod connectors;
pub mod http_base;
pub mod hub;
pub mod models;
pub mod orchestrator_http;
pub mod peer;
pub mod temporal_fleet;

pub use connectors::lindle;
pub use connectors::mas;
pub use connectors::mcp;
pub use connectors::procurement;

pub use agent_backend::{AgentBackend, AgentRegistry};
pub use card::{AgentCard, AgentCapabilities, AgentExtension, McpBinding};
pub use client::A2aClient;
pub use hub::{AuthContext, HubError, HubService};
pub use models::*;
