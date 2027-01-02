use coop_domain::Scope;
use coop_identity::AuthScheme;
use serde::{Deserialize, Serialize};
use serde_json::json;

fn is_false(flag: &bool) -> bool {
    !*flag
}

/// A2A Agent Card (hub manifest).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentCard {
    pub name: String,
    pub description: String,
    pub url: String,
    pub version: String,
    pub skills: Vec<Skill>,
    pub security: Vec<SecurityRequirement>,
    #[serde(default, skip_serializing_if = "AgentCapabilities::is_empty")]
    pub capabilities: AgentCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub scopes: Vec<Scope>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub overlay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityRequirement {
    pub scheme: AuthScheme,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A2A capabilities — MCP advertised as `extensions`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentCapabilities {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<AgentExtension>,
}

impl AgentCapabilities {
    fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentExtension {
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
}

pub const MCP_EXTENSION_URI: &str = "https://modelcontextprotocol.io";

/// Public MCP binding (no secrets) for the Agent Card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpBinding {
    pub id: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_agent: Option<String>,
}

impl McpBinding {
    pub fn from_backend(id: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            url: url.into(),
            fleet_id: None,
            for_agent: None,
        }
    }

    pub fn upsert(list: &mut Vec<Self>, binding: Self) {
        if let Some(slot) = list.iter_mut().find(|b| b.id == binding.id) {
            *slot = binding;
        } else {
            list.push(binding);
        }
    }

    pub fn to_extension(&self) -> AgentExtension {
        AgentExtension {
            uri: MCP_EXTENSION_URI.into(),
            description: Some(format!(
                "MCP via `{id}`{}",
                match (&self.fleet_id, &self.for_agent) {
                    (Some(f), Some(a)) => format!(" (fleet `{f}`, agent `{a}`)"),
                    (Some(f), None) => format!(" (fleet `{f}`)"),
                    (None, Some(a)) => format!(" (agent `{a}`)"),
                    (None, None) => String::new(),
                },
                id = self.id
            )),
            required: false,
            params: Some(json!({
                "id": self.id,
                "url": self.url,
                "target_agent": self.id,
                "fleet_id": self.fleet_id,
                "for_agent": self.for_agent,
            })),
        }
    }
}

pub fn security_for_auth(jwt: bool, mtls: bool) -> Vec<SecurityRequirement> {
    let mut s = vec![SecurityRequirement {
        scheme: AuthScheme::Bearer,
        description: Some("Bearer <api-key|jwt>; optional params.target_agent".into()),
    }];
    if jwt {
        s.push(SecurityRequirement {
            scheme: AuthScheme::OAuth2,
            description: Some("Bearer JWT access token".into()),
        });
        s.push(SecurityRequirement {
            scheme: AuthScheme::OpenIdConnect,
            description: Some("Bearer OIDC JWT".into()),
        });
    }
    if mtls {
        s.push(SecurityRequirement {
            scheme: AuthScheme::Mtls,
            description: Some("Proxy client-cert headers".into()),
        });
    }
    s
}

/// Build the gateway's A2A Agent Card from registered agents, auth config, and MCP bindings.
pub fn build_card(
    public_url: &str,
    agents: &crate::agent_backend::AgentRegistry,
    auth: &coop_identity::IdentityAuth,
    mcp: &[McpBinding],
    overlays: &[coop_graph::OverlayBinding],
    overlay_runs: impl Fn(&str, &str) -> bool,
) -> AgentCard {
    let catalog = agents.skill_catalog();
    let mut skills: Vec<Skill> = catalog
        .iter()
        .map(|(id, via)| Skill {
            name: id.clone(),
            description: format!("via agent `{via}`"),
            scopes: coop_registry::for_skill(id).into_iter().collect(),
            id: id.clone(),
            overlay: false,
        })
        .collect();
    for binding in overlays {
        if !overlay_runs(&binding.agent, &binding.skill) {
            continue;
        }
        if let Some((_, via)) = catalog.iter().find(|(id, _)| id == &binding.skill) {
            if via == &binding.agent {
                if let Some(existing) = skills.iter_mut().find(|skill| skill.id == binding.skill) {
                    existing.overlay = true;
                    existing.description = format!("via agent `{}` (overlay)", binding.agent);
                }
            }
            continue;
        }
        if skills.iter().any(|skill| skill.id == binding.skill) {
            continue;
        }
        skills.push(Skill {
            id: binding.skill.clone(),
            name: binding.skill.clone(),
            description: format!("via agent `{}` (overlay)", binding.agent),
            scopes: coop_registry::for_skill(&binding.skill)
                .into_iter()
                .collect(),
            overlay: true,
        });
    }
    AgentCard {
        name: "coop-gateway".into(),
        description: "Auth hub — route A2A to registered agent adapters.".into(),
        url: public_url.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        skills,
        security: security_for_auth(auth.jwt_enabled(), auth.mtls_enabled()),
        capabilities: AgentCapabilities {
            extensions: mcp.iter().map(McpBinding::to_extension).collect(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_on_card() {
        let b = McpBinding {
            id: "mcp".into(),
            url: "https://mcp.example/mcp".into(),
            fleet_id: Some("ProcureIQ".into()),
            for_agent: Some("agents-http".into()),
        };
        let p = b.to_extension().params.unwrap();
        assert_eq!(p["target_agent"], "mcp");
        assert_eq!(p["fleet_id"], "ProcureIQ");
    }
}
