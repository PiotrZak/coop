//! Shared config for one registered agent adapter.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentBackendKind {
    AgentsHttp,
    Mcp,
    A2aPeer,
    /// Opaque HTTP skill→route map (`MAS_BASE_URL`, etc.).
    MasHttp,
    /// In-hub sequencer (`procurement-orchestrator`) — calls sibling agents only.
    LocalOrchestrator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthStyle {
    Bearer,
    BearerAndLindleHeader,
    McpSecret,
}

/// Generic skill → upstream HTTP mapping (MasHttp + AgentsHttp).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillRoute {
    pub skill: String,
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query_only: bool,
}

impl SkillRoute {
    pub fn new(
        skill: impl Into<String>,
        method: impl Into<String>,
        path: impl Into<String>,
        query_only: bool,
    ) -> Self {
        Self {
            skill: skill.into(),
            method: method.into(),
            path: path.into(),
            query_only,
        }
    }
}

/// `id` is the hub `target_agent`.
#[derive(Clone)]
pub struct AgentBackendConfig {
    pub id: String,
    pub kind: AgentBackendKind,
    pub base_url: String,
    pub auth_secret: String,
    pub auth_style: AuthStyle,
    pub health_path: String,
    pub default_tenant_id: String,
    pub skills: Vec<String>,
    pub priority: u32,
    pub required: bool,
    /// Skill→HTTP routes (MasHttp / AgentsHttp). Empty for MCP / peers.
    pub routes: Vec<SkillRoute>,
}

impl std::fmt::Debug for AgentBackendConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentBackendConfig")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("base_url", &self.base_url)
            .field("auth_secret", &"***")
            .field("auth_style", &self.auth_style)
            .field("skills", &self.skills)
            .field("priority", &self.priority)
            .field("routes", &self.routes)
            .finish()
    }
}

impl AgentBackendConfig {
    pub fn supports(&self, skill: &str) -> bool {
        self.skills.iter().any(|s| s == skill)
    }

    pub fn route_for(&self, skill: &str) -> Option<&SkillRoute> {
        self.routes.iter().find(|r| r.skill == skill)
    }
}
