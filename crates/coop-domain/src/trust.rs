//! Assurance (proof strength) — independent of roles / permissions (PLAN_AUTH_TRUST).

use serde::{Deserialize, Serialize};

use crate::authz::{AuthorizationDecision, DenialReason};
use crate::rbac::{Principal, Scope};

/// How strongly the caller proved their identity. Never derived from roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssuranceLevel {
    Low = 1,
    Medium = 2,
    High = 3,
}

impl AssuranceLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// AuthN method → assurance. Roles never raise this.
    pub fn from_proof(proof: IdentityProof) -> Self {
        match proof {
            IdentityProof::SharedSecret => Self::Low,
            IdentityProof::OAuth2 | IdentityProof::OpenIdConnect => Self::Medium,
            IdentityProof::Mtls => Self::High,
        }
    }
}

impl std::fmt::Display for AssuranceLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Deprecated wire alias for [`AssuranceLevel`]. Prefer `assurance` in new code.
/// Kept so `coop_trust.band` and `/whoami` stay stable.
pub type TrustScore = AssuranceLevel;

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

impl std::fmt::Display for IdentityProof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Scope {
    /// Minimum assurance required for this permission (independent of roles).
    ///
    /// Inc 1–2: all scopes Low so shared-secret demos keep working; permission (not role×proof)
    /// is the gate. P2 step-up will raise Admin/fleet-manage mins to High (OIDC/mTLS).
    pub fn min_assurance(self) -> AssuranceLevel {
        let _ = self;
        AssuranceLevel::Low
    }

    /// Deprecated name — use [`Scope::min_assurance`].
    pub fn min_trust(self) -> AssuranceLevel {
        self.min_assurance()
    }
}

impl Principal {
    /// Assurance from AuthN proof only — roles never raise this.
    pub fn assurance(&self, proof: IdentityProof) -> AssuranceLevel {
        let _ = self;
        AssuranceLevel::from_proof(proof)
    }

    /// Deprecated alias for [`Principal::assurance`].
    pub fn trust_score(&self, proof: IdentityProof) -> AssuranceLevel {
        self.assurance(proof)
    }

    /// Permission ∧ assurance ≥ min. Returns assurance on allow.
    pub fn authorize_with_assurance(
        &self,
        scope: Scope,
        proof: IdentityProof,
    ) -> anyhow::Result<AssuranceLevel> {
        let assurance = self.assurance(proof);
        let checked = vec![scope.as_str().to_string()];
        if self.authorize(scope).is_err() {
            anyhow::bail!(
                "principal {} (roles {:?}) lacks `{scope}` ({})",
                self.agent_id,
                self.roles,
                DenialReason::PermissionDenied
            );
        }
        if assurance < scope.min_assurance() {
            anyhow::bail!(
                "principal {} assurance {assurance} below {:?} for `{scope}` ({})",
                self.agent_id,
                scope.min_assurance(),
                DenialReason::AssuranceInsufficient
            );
        }
        let _ = checked;
        Ok(assurance)
    }

    /// Deprecated name — use [`Principal::authorize_with_assurance`].
    pub fn authorize_with_trust(
        &self,
        scope: Scope,
        proof: IdentityProof,
    ) -> anyhow::Result<AssuranceLevel> {
        self.authorize_with_assurance(scope, proof)
    }

    /// Compose a shared [`AuthorizationDecision`] for a scope (no fleet check).
    pub fn decide_scope(&self, scope: Scope, proof: IdentityProof) -> AuthorizationDecision {
        let assurance = self.assurance(proof);
        let permissions_checked = vec![scope.as_str().to_string()];
        let agent_id = self.mapped_agent_id().map(str::to_string);
        if self.authorize(scope).is_err() {
            return AuthorizationDecision::deny(
                self.agent_id.clone(),
                agent_id,
                assurance,
                DenialReason::PermissionDenied,
                permissions_checked,
            );
        }
        if assurance < scope.min_assurance() {
            return AuthorizationDecision::deny(
                self.agent_id.clone(),
                agent_id,
                assurance,
                DenialReason::AssuranceInsufficient,
                permissions_checked,
            );
        }
        AuthorizationDecision::allow(
            self.agent_id.clone(),
            agent_id,
            assurance,
            permissions_checked,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rbac::Role;

    #[test]
    fn roles_do_not_raise_assurance() {
        let admin = Principal {
            agent_id: "a".into(),
            tenant_id: "t".into(),
            roles: vec![Role::Admin],
            fleet_ids: vec![],
        };
        assert_eq!(
            admin.assurance(IdentityProof::SharedSecret),
            AssuranceLevel::Low
        );
        let reader = Principal {
            agent_id: "r".into(),
            tenant_id: "t".into(),
            roles: vec![Role::Reader],
            fleet_ids: vec![],
        };
        assert_eq!(reader.assurance(IdentityProof::Mtls), AssuranceLevel::High);
        assert!(reader.authorize(Scope::FleetManage).is_err());
    }

    #[test]
    fn proof_does_not_raise_authority() {
        let reader = Principal {
            agent_id: "r".into(),
            tenant_id: "t".into(),
            roles: vec![Role::Reader],
            fleet_ids: vec![],
        };
        assert_eq!(reader.assurance(IdentityProof::Mtls), AssuranceLevel::High);
        assert!(reader
            .authorize_with_assurance(Scope::FleetManage, IdentityProof::Mtls)
            .is_err());
    }

    #[test]
    fn service_with_permission_and_low_assurance_still_registers_until_step_up() {
        let service = Principal {
            agent_id: "gw".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Service],
            fleet_ids: vec!["procurement".into()],
        };
        assert_eq!(
            service.assurance(IdentityProof::SharedSecret),
            AssuranceLevel::Low
        );
        assert!(service
            .authorize_with_assurance(Scope::AgentRegister, IdentityProof::SharedSecret)
            .is_ok());
    }
}
