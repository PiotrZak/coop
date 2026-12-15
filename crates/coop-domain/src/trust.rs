//! Identity-based trust score.

use serde::{Deserialize, Serialize};

use crate::rbac::{Principal, Role, Scope};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustScore {
    Untrusted = 0,
    Low = 1,
    Medium = 2,
    High = 3,
}

impl TrustScore {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Untrusted => "untrusted",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

impl std::fmt::Display for TrustScore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityProof {
    SharedSecret,
    OAuth2,
    OpenIdConnect,
    Mtls,
}

impl IdentityProof {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SharedSecret => "shared_secret",
            Self::OAuth2 => "oauth2",
            Self::OpenIdConnect => "openid_connect",
            Self::Mtls => "mtls",
        }
    }
}

impl Scope {
    pub fn min_trust(self) -> TrustScore {
        match self {
            Self::AgentRead | Self::TaskRead | Self::MessageRead | Self::AuditRead => {
                TrustScore::Low
            }
            Self::AgentConsult | Self::TaskCreate | Self::TaskExecute | Self::ToolInvoke => {
                TrustScore::Medium
            }
            Self::AgentRegister | Self::AgentDelete | Self::PolicyWrite => TrustScore::High,
        }
    }
}

impl Principal {
    pub fn trust_score(&self, proof: IdentityProof) -> TrustScore {
        let floor = self
            .roles
            .iter()
            .map(|r| match r {
                Role::Reader => TrustScore::Low,
                Role::Contributor | Role::Operator => TrustScore::Medium,
                Role::Admin | Role::Service => TrustScore::High,
            })
            .max()
            .unwrap_or(TrustScore::Untrusted);
        match proof {
            IdentityProof::SharedSecret => floor,
            IdentityProof::OAuth2 | IdentityProof::OpenIdConnect => floor.max(TrustScore::Medium),
            IdentityProof::Mtls => TrustScore::High,
        }
    }

    pub fn authorize_with_trust(
        &self,
        scope: Scope,
        proof: IdentityProof,
    ) -> anyhow::Result<TrustScore> {
        let scope = self.authorize(scope)?;
        let trust = self.trust_score(proof);
        if trust < scope.min_trust() {
            anyhow::bail!(
                "principal {} trust {trust} below {:?} for `{scope}`",
                self.agent_id,
                scope.min_trust()
            );
        }
        Ok(trust)
    }
}
