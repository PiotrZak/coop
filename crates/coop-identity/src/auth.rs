//! AuthN: mTLS → OIDC/OAuth2 JWT → shared secret.

use crate::directory::{bearer, credential_token, ApiKeyDirectory};
use crate::jwt::{is_jwt_bearer, JwtAuth};
use crate::lookup::{MtlsLookup, SharedSecretLookup};
use crate::mtls::MtlsDirectory;
use anyhow::{anyhow, Result};
use coop_domain::{
    AssuranceLevel, AuthenticationEvidence, AuthorizationDecision, IdentityProof, Principal,
    Scope,
};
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

    /// Demo / no-Redis: in-memory keys + env JWT / mTLS directory.
    pub async fn from_env() -> Result<Self> {
        Self::from_lookups_env(
            Arc::new(ApiKeyDirectory::demo()),
            MtlsDirectory::from_env().map(|m| Arc::new(m) as Arc<dyn MtlsLookup>),
        )
        .await
    }

    /// Shared construction: lookups + env JWT; mTLS only if a backend is provided.
    pub async fn from_lookups_env(
        keys: Arc<dyn SharedSecretLookup>,
        mtls: Option<Arc<dyn MtlsLookup>>,
    ) -> Result<Self> {
        let jwt = JwtAuth::from_env().await?;
        if jwt.is_some() {
            tracing::info!("OIDC/OAuth2 JWT AuthN enabled");
        }
        if mtls.is_some() {
            tracing::info!("mTLS proxy-header AuthN enabled");
        }
        Ok(Self::with_lookups(keys, jwt, mtls))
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
        scope: Scope,
    ) -> Result<(Principal, AssuranceLevel, IdentityProof)> {
        let (principal, proof) = self.authenticate(headers).await?;
        let assurance = principal.authorize_with_assurance(scope, proof)?;
        Ok((principal, assurance, proof))
    }

    /// AuthN + scope AuthZ as a shared [`AuthorizationDecision`].
    pub async fn authorize_decision(
        &self,
        headers: &HeaderMap,
        scope: Scope,
    ) -> Result<(Principal, AuthenticationEvidence, AuthorizationDecision)> {
        let (principal, proof) = self.authenticate(headers).await?;
        let evidence = AuthenticationEvidence::from_proof(proof);
        let decision = principal.decide_scope(scope, proof);
        if !decision.allowed {
            let reason = decision
                .reason
                .map(|r| r.to_string())
                .unwrap_or_else(|| "denied".into());
            anyhow::bail!(
                "principal {} denied `{scope}`: {reason}",
                principal.agent_id
            );
        }
        Ok((principal, evidence, decision))
    }
}
