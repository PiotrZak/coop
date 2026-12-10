//! AuthN: mTLS → OIDC/OAuth2 JWT → shared secret.

use crate::directory::{bearer, credential_token, ApiKeyDirectory};
use crate::jwt::{is_jwt_bearer, JwtAuth};
use crate::lookup::{MtlsLookup, SharedSecretLookup};
use crate::mtls::MtlsDirectory;
use anyhow::{anyhow, Result};
use coop_domain::{IdentityProof, Principal, TrustScore};
use http::HeaderMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct IdentityAuth {
    keys: Arc<dyn SharedSecretLookup>,
    jwt: Option<JwtAuth>,
    mtls: Option<Arc<dyn MtlsLookup>>,
}

impl IdentityAuth {
    pub fn new(keys: ApiKeyDirectory, jwt: Option<JwtAuth>, mtls: Option<MtlsDirectory>) -> Self {
        Self {
            keys: Arc::new(keys),
            jwt,
            mtls: mtls.map(|m| Arc::new(m) as Arc<dyn MtlsLookup>),
        }
    }

    pub fn with_lookups(
        keys: Arc<dyn SharedSecretLookup>,
        jwt: Option<JwtAuth>,
        mtls: Option<Arc<dyn MtlsLookup>>,
    ) -> Self {
        Self { keys, jwt, mtls }
    }

    pub async fn from_env() -> Result<Self> {
        let jwt = JwtAuth::from_env().await?;
        let mtls = MtlsDirectory::from_env();
        if jwt.is_some() {
            tracing::info!("OIDC/OAuth2 JWT AuthN enabled");
        }
        if mtls.is_some() {
            tracing::info!("mTLS proxy-header AuthN enabled");
        }
        Ok(Self::new(ApiKeyDirectory::demo(), jwt, mtls))
    }

    pub fn jwt_enabled(&self) -> bool {
        self.jwt.is_some()
    }

    pub fn mtls_enabled(&self) -> bool {
        self.mtls.is_some()
    }

    pub async fn authenticate(&self, headers: &HeaderMap) -> Result<(Principal, IdentityProof)> {
        if let Some(mtls) = &self.mtls {
            if let Some(subject) = MtlsDirectory::verified_subject(headers)? {
                let principal = mtls
                    .lookup_subject(&subject)
                    .await?
                    .ok_or_else(|| anyhow!("mTLS subject `{subject}` not registered"))?;
                return Ok((principal, IdentityProof::Mtls));
            }
        }
        if let Some(jwt) = &self.jwt {
            if let Some(token) = bearer(headers) {
                if is_jwt_bearer(token) {
                    return jwt.authenticate(token);
                }
            }
        }
        let token = credential_token(headers)
            .ok_or_else(|| anyhow!("missing credentials (Bearer or X-API-Key)"))?;
        let principal = self
            .keys
            .lookup(token)
            .await?
            .ok_or_else(|| anyhow!("invalid credentials"))?;
        Ok((principal, IdentityProof::SharedSecret))
    }

    pub async fn authenticate_and_authorize(
        &self,
        headers: &HeaderMap,
        skill: &str,
    ) -> Result<(Principal, TrustScore, IdentityProof)> {
        let (principal, proof) = self.authenticate(headers).await?;
        let trust = principal.authorize_with_trust(skill, proof)?;
        Ok((principal, trust, proof))
    }
}
