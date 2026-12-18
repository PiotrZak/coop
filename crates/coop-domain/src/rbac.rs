//! Hub AuthZ: `resource:verb` scopes; roles are preset bundles (Admin ≠ Act).

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "agent:read")]
    AgentRead,
    #[serde(rename = "task:read")]
    TaskRead,
    #[serde(rename = "message:read")]
    MessageRead,
    #[serde(rename = "agent:consult")]
    AgentConsult,
    #[serde(rename = "task:create")]
    TaskCreate,
    #[serde(rename = "task:execute")]
    TaskExecute,
    #[serde(rename = "tool:invoke")]
    ToolInvoke,
    #[serde(rename = "agent:register")]
    AgentRegister,
    #[serde(rename = "agent:delete")]
    AgentDelete,
    #[serde(rename = "policy:write")]
    PolicyWrite,
    #[serde(rename = "audit:read")]
    AuditRead,
    #[serde(rename = "fleet:read")]
    FleetRead,
    #[serde(rename = "fleet:create")]
    FleetCreate,
    #[serde(rename = "fleet:manage")]
    FleetManage,
    #[serde(rename = "fleet:member.manage")]
    FleetMemberManage,
    #[serde(rename = "fleet:run.start")]
    FleetRunStart,
    #[serde(rename = "fleet:run.signal")]
    FleetRunSignal,
    #[serde(rename = "fleet:run.read")]
    FleetRunRead,
}

const READ: &[Scope] = &[
    Scope::AgentRead,
    Scope::TaskRead,
    Scope::MessageRead,
    Scope::FleetRead,
    Scope::FleetRunRead,
];
const CONSULT: &[Scope] = &[Scope::AgentConsult];
const ACT: &[Scope] = &[
    Scope::TaskCreate,
    Scope::TaskExecute,
    Scope::ToolInvoke,
    Scope::FleetRunStart,
    Scope::FleetRunSignal,
];
const ADMIN: &[Scope] = &[
    Scope::AgentRegister,
    Scope::AgentDelete,
    Scope::PolicyWrite,
    Scope::AuditRead,
    Scope::FleetCreate,
    Scope::FleetManage,
    Scope::FleetMemberManage,
    Scope::FleetRead,
    Scope::FleetRunRead,
];

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgentRead => "agent:read",
            Self::TaskRead => "task:read",
            Self::MessageRead => "message:read",
            Self::AgentConsult => "agent:consult",
            Self::TaskCreate => "task:create",
            Self::TaskExecute => "task:execute",
            Self::ToolInvoke => "tool:invoke",
            Self::AgentRegister => "agent:register",
            Self::AgentDelete => "agent:delete",
            Self::PolicyWrite => "policy:write",
            Self::AuditRead => "audit:read",
            Self::FleetRead => "fleet:read",
            Self::FleetCreate => "fleet:create",
            Self::FleetManage => "fleet:manage",
            Self::FleetMemberManage => "fleet:member.manage",
            Self::FleetRunStart => "fleet:run.start",
            Self::FleetRunSignal => "fleet:run.signal",
            Self::FleetRunRead => "fleet:run.read",
        }
    }
}

impl std::fmt::Display for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Reader,
    Contributor,
    Operator,
    Admin,
    Service,
}

impl Role {
    pub fn grants(self, scope: Scope) -> bool {
        match self {
            Self::Reader => READ.contains(&scope),
            Self::Contributor => READ.contains(&scope) || CONSULT.contains(&scope),
            Self::Operator => {
                READ.contains(&scope) || CONSULT.contains(&scope) || ACT.contains(&scope)
            }
            Self::Admin => ADMIN.contains(&scope),
            // Service may register agents / manage fleets, but not Identity policy
            // (principal create / API key mint) — PLAN_IDENTITY_PROVISION.
            Self::Service => {
                READ.contains(&scope)
                    || CONSULT.contains(&scope)
                    || ACT.contains(&scope)
                    || matches!(
                        scope,
                        Scope::AgentRegister
                            | Scope::AgentDelete
                            | Scope::AuditRead
                            | Scope::FleetCreate
                            | Scope::FleetManage
                            | Scope::FleetMemberManage
                            | Scope::FleetRead
                            | Scope::FleetRunRead
                    )
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalStatus {
    #[default]
    Active,
    Disabled,
}

impl PrincipalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Disabled => "disabled",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Principal {
    /// Directory principal id (AuthN subject / Redis key). Never taken from request bodies.
    pub agent_id: String,
    pub tenant_id: String,
    pub roles: Vec<Role>,
    /// Explicit fleet allow-list for scoped Service/Admin grants (PLAN_AUTH_TRUST).
    /// Empty = no fleet bypass (membership required). Never treat role alone as all-fleets.
    #[serde(default)]
    pub fleet_ids: Vec<String>,
    #[serde(default)]
    pub status: PrincipalStatus,
    /// Bumped when identity grants / status change (AuthZ freshness).
    #[serde(default)]
    pub identity_revision: u64,
}

impl Principal {
    pub fn is_active(&self) -> bool {
        self.status.is_active()
    }

    pub fn is_service_or_admin(&self) -> bool {
        self.roles
            .iter()
            .any(|r| matches!(r, Role::Service | Role::Admin))
    }

    /// Optional canonical agent mapping (PLAN_AUTH_TRUST). Empty id ⇒ unbound (human Admin).
    pub fn mapped_agent_id(&self) -> Option<&str> {
        if !self.is_active() {
            return None;
        }
        (!self.agent_id.is_empty()).then_some(self.agent_id.as_str())
    }

    /// True when this principal has an explicit scoped grant for `fleet_id`.
    pub fn has_fleet_scope(&self, fleet_id: &str) -> bool {
        self.is_service_or_admin() && self.fleet_ids.iter().any(|id| id == fleet_id)
    }

    /// Authorize against a resolved [`Scope`] (skill→scope mapping lives in Registry).
    pub fn authorize(&self, scope: Scope) -> Result<Scope> {
        if self.roles.iter().any(|r| r.grants(scope)) {
            Ok(scope)
        } else {
            bail!(
                "principal {} (roles {:?}) lacks `{scope}`",
                self.agent_id,
                self.roles
            )
        }
    }
}
