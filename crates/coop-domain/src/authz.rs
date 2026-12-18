//! Shared authorization contract (PLAN_AUTH_TRUST).

use serde::{Deserialize, Serialize};

use crate::rbac::Scope;
use crate::trust::{AssuranceLevel, IdentityProof};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthenticationEvidence {
    pub method: IdentityProof,
    pub assurance: AssuranceLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<String>,
}

impl AuthenticationEvidence {
    pub fn from_proof(method: IdentityProof) -> Self {
        Self {
            assurance: AssuranceLevel::from_proof(method),
            method,
            issuer: None,
            credential_id: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationRequest {
    pub principal_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_agent_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenialReason {
    Unauthenticated,
    PrincipalDisabled,
    CredentialInvalid,
    IdentityMappingMissing,
    PermissionDenied,
    AssuranceInsufficient,
    FleetNotFound,
    FleetSuspended,
    NotFleetMember,
    TargetNotFleetMember,
    StaleAuthorizationState,
}

impl DenialReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unauthenticated => "unauthenticated",
            Self::PrincipalDisabled => "principal_disabled",
            Self::CredentialInvalid => "credential_invalid",
            Self::IdentityMappingMissing => "identity_mapping_missing",
            Self::PermissionDenied => "permission_denied",
            Self::AssuranceInsufficient => "assurance_insufficient",
            Self::FleetNotFound => "fleet_not_found",
            Self::FleetSuspended => "fleet_suspended",
            Self::NotFleetMember => "not_fleet_member",
            Self::TargetNotFleetMember => "target_not_fleet_member",
            Self::StaleAuthorizationState => "stale_authorization_state",
        }
    }
}

impl std::fmt::Display for DenialReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationDecision {
    pub allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<DenialReason>,
    pub principal_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_revision: Option<u64>,
    pub assurance: AssuranceLevel,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions_checked: Vec<String>,
}

/// Dual revocation domains (Identity + Fleet) for AuthZ freshness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AuthorizationVersion {
    pub identity_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet_revision: Option<u64>,
}

impl AuthorizationDecision {
    pub fn allow(
        principal_id: impl Into<String>,
        agent_id: Option<String>,
        assurance: AssuranceLevel,
        permissions_checked: Vec<String>,
    ) -> Self {
        Self {
            allowed: true,
            reason: None,
            principal_id: principal_id.into(),
            agent_id,
            fleet_id: None,
            fleet_revision: None,
            identity_revision: None,
            assurance,
            permissions_checked,
        }
    }

    pub fn deny(
        principal_id: impl Into<String>,
        agent_id: Option<String>,
        assurance: AssuranceLevel,
        reason: DenialReason,
        permissions_checked: Vec<String>,
    ) -> Self {
        Self {
            allowed: false,
            reason: Some(reason),
            principal_id: principal_id.into(),
            agent_id,
            fleet_id: None,
            fleet_revision: None,
            identity_revision: None,
            assurance,
            permissions_checked,
        }
    }

    pub fn with_identity_revision(mut self, rev: u64) -> Self {
        self.identity_revision = Some(rev);
        self
    }

    pub fn with_fleet(mut self, fleet_id: impl Into<String>, revision: u64) -> Self {
        self.fleet_id = Some(fleet_id.into());
        self.fleet_revision = Some(revision);
        self
    }
}
