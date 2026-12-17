//! Shared-secret / API-key AuthN.

use crate::lookup::SharedSecretLookup;
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use coop_domain::{Principal, Role};
use http::header::{HeaderMap, AUTHORIZATION};
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct ApiKeyDirectory {
    keys: HashMap<String, Principal>,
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
                },
            ),
            (
                "agent-b-demo-key".into(),
                Principal {
                    agent_id: "agent-b".into(),
                    tenant_id: "tenant-b".into(),
                    roles: vec![Role::Operator],
                    fleet_ids: vec![],
                },
            ),
            (
                "reader-demo-key".into(),
                Principal {
                    agent_id: "reader".into(),
                    tenant_id: "shared".into(),
                    roles: vec![Role::Reader],
                    fleet_ids: vec![],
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

    pub fn authenticate(&self, headers: &HeaderMap) -> Result<Principal> {
        let token = bearer(headers)
            .or_else(|| api_key(headers))
            .ok_or_else(|| anyhow!("missing credentials (Bearer or X-API-Key)"))?;
        self.lookup_key(token)
            .ok_or_else(|| anyhow!("invalid credentials"))
    }
}

#[async_trait]
impl SharedSecretLookup for ApiKeyDirectory {
    async fn lookup(&self, token: &str) -> Result<Option<Principal>> {
        Ok(self.lookup_key(token))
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
