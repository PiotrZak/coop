//! Backend factories for `POST /agents/connect`, split by transport:
//! - [`domain`] — HTTP / domain route-based backends (`AgentsHttp`, `MasHttp`, `A2aPeer`)
//! - [`mcp`] — MCP servers (`Mcp`, skills discovered via `tools/list`)

mod domain;
mod mcp;

pub use domain::{agents_http_config, default_agent_routes, mas_config, peer_config};
pub use mcp::{mcp_config, mcp_config_with_auth};
