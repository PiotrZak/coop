//! Identity lookup traits backed by Redis Iris.

use crate::client::CoopStore;
use anyhow::Result;
use async_trait::async_trait;
use coop_domain::Principal;
use coop_identity::{MtlsLookup, SharedSecretLookup};

#[async_trait]
impl SharedSecretLookup for CoopStore {
    async fn lookup(&self, token: &str) -> Result<Option<Principal>> {
        self.resolve_api_key(token).await
    }
}

#[async_trait]
impl MtlsLookup for CoopStore {
    async fn lookup_subject(&self, subject_or_cn: &str) -> Result<Option<Principal>> {
        self.resolve_mtls_subject(subject_or_cn).await
    }
}
