//! mTLS via TLS-terminator proxy headers.

use crate::lookup::MtlsLookup;
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use coop_domain::{Principal, Role};
use http::HeaderMap;
use std::collections::HashMap;
use std::env;

#[derive(Debug, Clone, Default)]
pub struct MtlsDirectory {
    by_subject: HashMap<String, Principal>,
}

impl MtlsDirectory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, subject_or_cn: impl Into<String>, principal: Principal) {
        self.by_subject.insert(subject_or_cn.into(), principal);
    }

    /// Demo CN bindings for local/dev and Redis seed-if-empty.
    pub fn demo_entries() -> Vec<(String, Principal)> {
        let p = Principal {
            agent_id: "operator".into(),
            tenant_id: "shared".into(),
            roles: vec![Role::Operator],
            fleet_ids: vec![],
            status: Default::default(),
            identity_revision: 0,
        };
        vec![
            ("operator.agents.local".into(), p.clone()),
            ("CN=operator.agents.local".into(), p),
        ]
    }

    pub fn demo() -> Self {
        let mut d = Self::new();
        for (subject, principal) in Self::demo_entries() {
            d.register(subject, principal);
        }
        d
    }

    pub fn from_env() -> Option<Self> {
        let flag = env::var("COOP_MTLS_PROXY_HEADERS").ok()?;
        matches!(flag.to_ascii_lowercase().as_str(), "1" | "true" | "yes").then(Self::demo)
    }

    pub fn mtls_proxy_headers_enabled() -> bool {
        matches!(
            env::var("COOP_MTLS_PROXY_HEADERS")
                .ok()
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "1" | "true" | "yes"
        )
    }

    /// True when the request carries proxy client-cert verify headers (possibly forged).
    pub fn client_supplied_mtls_headers(headers: &HeaderMap) -> bool {
        verified(headers) || subject(headers).is_some()
    }

    /// `Ok(None)` if headers do not indicate a verified client cert.
    /// `Ok(Some(subject))` when verified (CN preferred when DN present).
    pub fn verified_subject(headers: &HeaderMap) -> Result<Option<String>> {
        if !verified(headers) {
            return Ok(None);
        }
        let subject = subject(headers)
            .ok_or_else(|| anyhow!("mTLS verified but missing client subject header"))?;
        let cn = extract_cn(subject).unwrap_or(subject);
        Ok(Some(cn.to_string()))
    }

    /// `Ok(None)` if headers do not indicate a verified client cert.
    pub fn try_authenticate(&self, headers: &HeaderMap) -> Result<Option<Principal>> {
        let Some(resolved) = Self::verified_subject(headers)? else {
            return Ok(None);
        };
        self.by_subject
            .get(&resolved)
            .cloned()
            .or_else(|| {
                // Also try full DN if CN lookup failed and headers had DN.
                subject(headers).and_then(|dn| self.by_subject.get(dn).cloned())
            })
            .map(Some)
            .ok_or_else(|| anyhow!("mTLS subject `{resolved}` not registered"))
    }
}

#[async_trait]
impl MtlsLookup for MtlsDirectory {
    async fn lookup_subject(&self, subject_or_cn: &str) -> Result<Option<Principal>> {
        Ok(self.by_subject.get(subject_or_cn).cloned())
    }
}

fn verified(headers: &HeaderMap) -> bool {
    eq(headers, "x-ssl-client-verify", "SUCCESS")
        || eq(headers, "x-ssl-client-verify", "success")
        || eq(headers, "x-forwarded-tls-client-cert-verify", "SUCCESS")
        || eq(headers, "x-client-cert-verified", "true")
        || eq(headers, "x-client-cert-verified", "1")
}

fn subject(headers: &HeaderMap) -> Option<&str> {
    for name in [
        "x-ssl-client-s-dn",
        "x-ssl-client-dn",
        "x-forwarded-client-cert-dn",
        "x-client-cert-dn",
        "x-client-cert-subject",
    ] {
        if let Some(v) = headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
        {
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

fn eq(headers: &HeaderMap, name: &str, expected: &str) -> bool {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case(expected))
}

fn extract_cn(dn: &str) -> Option<&str> {
    dn.split(',').find_map(|part| {
        let part = part.trim();
        part.strip_prefix("CN=")
            .or_else(|| part.strip_prefix("cn="))
            .map(str::trim)
    })
}
