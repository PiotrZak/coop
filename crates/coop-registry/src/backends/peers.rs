//! A2A peer backend factory (`POST /agents/connect` kind=`a2a_peer`).

use crate::backend::{AgentBackendConfig, AgentBackendKind, AuthStyle};

/// Build an A2A peer adapter config for `POST /agents/connect`.
pub fn peer_config(
    id: impl Into<String>,
    base_url: impl Into<String>,
    auth_secret: impl Into<String>,
    skills: Vec<String>,
) -> AgentBackendConfig {
    AgentBackendConfig {
        id: id.into(),
        kind: AgentBackendKind::A2aPeer,
        base_url: base_url.into().trim_end_matches('/').into(),
        auth_secret: auth_secret.into(),
        auth_style: AuthStyle::Bearer,
        health_path: "/.well-known/agent.json".into(),
        default_tenant_id: "shared".into(),
        skills: if skills.is_empty() {
            vec!["peer.message".into()]
        } else {
            skills
        },
        priority: 50,
        routes: vec![],
    }
}
