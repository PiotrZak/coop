//! Shared-secret / API-key AuthN.

use crate::lookup::SharedSecretLookup;
use anyhow::{anyhow, bail, Result};
use async_trait::async_trait;
use coop_domain::{DenialReason, Principal, PrincipalStatus, Role};
use http::header::{HeaderMap, AUTHORIZATION};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default)]
pub struct ApiKeyDirectory {
    keys: HashMap<String, Principal>,
    /// Revoked credential tokens (PLAN_AUTH_TRUST revocation).
    revoked: HashSet<String>,
}

impl ApiKeyDirectory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, key: impl Into<String>, principal: Principal) {
        self.keys.insert(key.into(), principal);
    }

    /// Demo API keys used for local/dev and Redis seed-if-empty.
    pub fn demo_entries() -> Vec<(String, Principal)> {
        vec![
            (
                "agent-a-demo-key".into(),
                Principal {
                    agent_id: "agent-a".into(),
                    tenant_id: "tenant-a".into(),
                    roles: vec![Role::Operator],
                    fleet_ids: vec![],
                    status: Default::default(),
                    identity_revision: 0,
                },
            ),
            (
                "agent-b-demo-key".into(),
                Principal {
                    agent_id: "agent-b".into(),
                    tenant_id: "tenant-b".into(),
                    roles: vec![Role::Operator],
                    fleet_ids: vec![],
                    status: Default::default(),
                    identity_revision: 0,
                },
            ),
            (
                "reader-demo-key".into(),
                Principal {
                    agent_id: "reader".into(),
                    tenant_id: "shared".into(),
                    roles: vec![Role::Reader],
                    fleet_ids: vec![],
                    status: Default::default(),
                    identity_revision: 0,
                },
            ),
            (
                "gateway-service-key".into(),
                Principal {
                    agent_id: "coop-gateway".into(),
                    tenant_id: "shared".into(),
                    roles: vec![Role::Service],
                    // Explicit scoped grant — not blanket all-fleets (PLAN_AUTH_TRUST).
                    fleet_ids: vec!["procurement".into()],
                    status: Default::default(),
                    identity_revision: 0,
                },
            ),
            (
                "admin-demo-key".into(),
                Principal {
                    agent_id: "coop-admin".into(),
                    tenant_id: "shared".into(),
                    roles: vec![Role::Admin],
                    fleet_ids: vec![],
                    status: Default::default(),
                    identity_revision: 0,
                },
            ),
        ]
    }

    pub fn demo() -> Self {
        let mut d = Self::new();
        for (key, principal) in Self::demo_entries() {
            d.register(key, principal);
        }
        d
    }

    pub fn lookup_key(&self, token: &str) -> Option<Principal> {
        self.keys.get(token).cloned()
    }

    /// Revoke a credential token (subsequent AuthN → credential_invalid).
    pub fn revoke_key(&mut self, token: impl Into<String>) {
        let token = token.into();
        self.keys.remove(&token);
        self.revoked.insert(token);
    }

    /// Disable a principal (all remaining keys for that agent_id fail AuthN).
    pub fn disable_principal(&mut self, agent_id: &str) {
        for p in self.keys.values_mut() {
            if p.agent_id == agent_id {
                p.status = PrincipalStatus::Disabled;
                p.identity_revision = p.identity_revision.saturating_add(1);
            }
        }
    }

    pub fn find_by_agent_id(&self, agent_id: &str) -> Option<Principal> {
        self.keys.values().find(|p| p.agent_id == agent_id).cloned()
    }

    pub fn authenticate(&self, headers: &HeaderMap) -> Result<Principal> {
        let token = bearer(headers)
            .or_else(|| api_key(headers))
            .ok_or_else(|| anyhow!("missing credentials (Bearer or X-API-Key)"))?;
        if self.revoked.contains(token) {
            bail!("invalid credentials ({})", DenialReason::CredentialInvalid);
        }
        let p = self
            .lookup_key(token)
            .ok_or_else(|| anyhow!("invalid credentials ({})", DenialReason::CredentialInvalid))?;
        if !p.is_active() {
            bail!(
                "principal {} disabled ({})",
                p.agent_id,
                DenialReason::PrincipalDisabled
            );
        }
        Ok(p)
    }
}

#[async_trait]
impl SharedSecretLookup for ApiKeyDirectory {
    async fn lookup(&self, token: &str) -> Result<Option<Principal>> {
        if self.revoked.contains(token) {
            bail!("invalid credentials ({})", DenialReason::CredentialInvalid);
        }
        Ok(self.lookup_key(token))
    }

    async fn by_agent_id(&self, agent_id: &str) -> Result<Option<Principal>> {
        Ok(self.find_by_agent_id(agent_id))
    }
}

pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

pub(crate) fn api_key(headers: &HeaderMap) -> Option<&str> {
    headers.get("x-api-key")?.to_str().ok().map(str::trim)
}

pub fn credential_token(headers: &HeaderMap) -> Option<&str> {
    bearer(headers).or_else(|| api_key(headers))
}
