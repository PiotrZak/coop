//! Shared backend config, kind defaults, and runtime registry state.

use crate::backends;
use anyhow::Result;
use coop_domain::Fleet;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentBackendKind {
    #[serde(alias = "agents_http")]
    Lindle,
    Mcp,
    A2aPeer,
    /// MAS FastAPI HTTP skill→route adapter (registered via `POST /agents/connect`).
    MasHttp,
}

impl AgentBackendKind {
    pub fn parse(raw: &str) -> std::result::Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lindle" | "agents_http" | "agents-http" => Ok(Self::Lindle),
            "mas" | "mas_http" | "mas-http" => Ok(Self::MasHttp),
            "a2a_peer" | "peer" => Ok(Self::A2aPeer),
            "mcp" => Ok(Self::Mcp),
            other => Err(format!(
                "unsupported kind `{other}` (use lindle, agents_http, mas, a2a_peer, or mcp)"
            )),
        }
    }

    pub fn default_id(self) -> &'static str {
        match self {
            Self::Lindle => "agents-http",
            Self::MasHttp => "mas",
            Self::A2aPeer => "peer",
            Self::Mcp => "mcp",
        }
    }

    pub fn default_auth_style(self) -> AuthStyle {
        match self {
            Self::Lindle => AuthStyle::BearerAndLindleHeader,
            Self::Mcp => AuthStyle::McpSecret,
            Self::MasHttp | Self::A2aPeer => AuthStyle::Bearer,
        }
    }

    pub fn default_health_path(self) -> &'static str {
        match self {
            Self::Lindle => "/health",
            Self::MasHttp => "/docs",
            Self::Mcp => "/mcp/",
            Self::A2aPeer => "/.well-known/agent.json",
        }
    }

    pub fn default_tenant_id(self) -> &'static str {
        match self {
            Self::A2aPeer => "shared",
            _ => "demo-tenant",
        }
    }

    pub fn default_priority(self) -> u32 {
        match self {
            Self::Mcp => 0,
            Self::Lindle => 10,
            Self::MasHttp => 20,
            Self::A2aPeer => 50,
        }
    }

    pub fn default_routes(self) -> Vec<SkillRoute> {
        match self {
            Self::Lindle => backends::default_agent_routes(),
            Self::MasHttp => backends::mas_routes(),
            Self::Mcp | Self::A2aPeer => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthStyle {
    Bearer,
    BearerAndLindleHeader,
    McpSecret,
}

/// Generic skill → upstream HTTP mapping (`MasHttp` + `AgentsHttp`).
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

/// Registered agent adapter (`id` is the hub `target_agent`).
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
    /// Skill→HTTP routes (`MasHttp` / `AgentsHttp`). Empty for MCP / peers.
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
    /// Construct a backend config with per-kind defaults and default route catalog.
    pub fn new(
        kind: AgentBackendKind,
        id: Option<String>,
        base_url: impl Into<String>,
        auth_secret: impl Into<String>,
    ) -> Self {
        let routes = kind.default_routes();
        let skills = if !routes.is_empty() {
            routes.iter().map(|r| r.skill.clone()).collect()
        } else if kind == AgentBackendKind::A2aPeer {
            vec!["peer.message".into()]
        } else {
            Vec::new()
        };
        Self {
            id: id.unwrap_or_else(|| kind.default_id().into()),
            kind,
            base_url: base_url.into().trim_end_matches('/').into(),
            auth_secret: auth_secret.into(),
            auth_style: kind.default_auth_style(),
            health_path: kind.default_health_path().into(),
            default_tenant_id: kind.default_tenant_id().into(),
            skills,
            priority: kind.default_priority(),
            routes,
        }
    }

    pub fn with_routes(mut self, routes: Vec<SkillRoute>) -> Self {
        if !routes.is_empty() {
            self.skills = routes.iter().map(|r| r.skill.clone()).collect();
        }
        self.routes = routes;
        self
    }

    pub fn with_skills(mut self, skills: Vec<String>) -> Self {
        if !skills.is_empty() {
            self.skills = skills;
        }
        self
    }

    pub fn with_auth_style(mut self, auth_style: AuthStyle) -> Self {
        self.auth_style = auth_style;
        self
    }

    pub fn with_default_tenant_id(mut self, tenant_id: impl Into<String>) -> Self {
        self.default_tenant_id = tenant_id.into();
        self
    }

    pub fn with_health_path(mut self, health_path: impl Into<String>) -> Self {
        self.health_path = health_path.into();
        self
    }

    pub fn supports(&self, skill: &str) -> bool {
        self.skills.iter().any(|s| s == skill)
    }

    pub fn route_for(&self, skill: &str) -> Option<&SkillRoute> {
        self.routes.iter().find(|r| r.skill == skill)
    }
}

/// Runtime registry: backends + fleets loaded from Redis or `POST /agents/connect`.
#[derive(Debug, Clone, Default)]
pub struct RegistryConfig {
    pub backends: Vec<AgentBackendConfig>,
    pub fleets: Vec<Fleet>,
}

impl RegistryConfig {
    /// Empty boot seed; backends and fleets come from Redis or `POST /agents/connect`.
    pub fn from_env() -> Result<Self> {
        Ok(Self::default())
    }

    pub fn push(&mut self, backend: AgentBackendConfig) {
        self.backends.push(backend);
        self.backends.sort_by_key(|b| b.priority);
    }

    pub fn by_id(&self, agent_id: &str) -> Option<&AgentBackendConfig> {
        self.backends.iter().find(|b| b.id == agent_id)
    }

    pub fn backend_for_skill(&self, skill: &str) -> Option<&AgentBackendConfig> {
        self.backends
            .iter()
            .filter(|b| b.supports(skill))
            .min_by_key(|b| b.priority)
    }
}
