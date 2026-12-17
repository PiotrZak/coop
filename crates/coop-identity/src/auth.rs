//! AuthN: mTLS → OIDC/OAuth2 JWT → shared secret (PLAN_AUTH_TRUST §9).

use crate::directory::{bearer, credential_token, ApiKeyDirectory};
use crate::jwt::{is_jwt_bearer, JwtAuth};
use crate::lookup::{MtlsLookup, SharedSecretLookup};
use crate::mtls::MtlsDirectory;
use anyhow::{anyhow, bail, Result};
use coop_domain::{
    AssuranceLevel, AuthenticationEvidence, AuthorizationDecision, DenialReason, IdentityProof,
    Principal, Scope,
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
        // Reject client-forged proxy cert headers when mTLS AuthN is not enabled.
        if self.mtls.is_none() && MtlsDirectory::client_supplied_mtls_headers(headers) {
            bail!(
                "untrusted mtls proxy headers ({})",
                DenialReason::CredentialInvalid
            );
        }

        let mtls_id = if let Some(mtls) = &self.mtls {
            if let Some(subject) = MtlsDirectory::verified_subject(headers)? {
                let principal = mtls
                    .lookup_subject(&subject)
                    .await
                    .map_err(|e| anyhow!("identity unavailable: {e}"))?
                    .ok_or_else(|| {
                        anyhow!(
                            "mTLS subject `{subject}` not registered ({})",
                            DenialReason::CredentialInvalid
                        )
                    })?;
                Some((principal, IdentityProof::Mtls))
            } else {
                None
            }
        } else {
            None
        };

        let bearer_id = if let Some(jwt) = &self.jwt {
            if let Some(token) = bearer(headers) {
                if is_jwt_bearer(token) {
                    let validated = jwt.validate(token)?;
                    let principal = self
                        .keys
                        .by_agent_id(&validated.subject)
                        .await
                        .map_err(|e| anyhow!("identity unavailable: {e}"))?
                        .ok_or_else(|| {
                            anyhow!(
                                "JWT sub `{}` not in identity directory ({})",
                                validated.subject,
                                DenialReason::IdentityMappingMissing
                            )
                        })?;
                    Some((principal, validated.proof))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        let secret_id = if mtls_id.is_none() && bearer_id.is_none() {
            let token = credential_token(headers).ok_or_else(|| {
                anyhow!(
                    "missing credentials (Bearer or X-API-Key) ({})",
                    DenialReason::Unauthenticated
                )
            })?;
            let principal = self
                .keys
                .lookup(token)
                .await
                .map_err(|e| anyhow!("identity unavailable: {e}"))?
                .ok_or_else(|| {
                    anyhow!("invalid credentials ({})", DenialReason::CredentialInvalid)
                })?;
            Some((principal, IdentityProof::SharedSecret))
        } else if credential_token(headers).is_some()
            && bearer_id.is_none()
            && !bearer(headers).map(is_jwt_bearer).unwrap_or(false)
        {
            // Shared secret presented alongside another method — resolve for conflict check.
            let token = credential_token(headers).unwrap();
            let principal = self
                .keys
                .lookup(token)
                .await
                .map_err(|e| anyhow!("identity unavailable: {e}"))?
                .ok_or_else(|| {
                    anyhow!("invalid credentials ({})", DenialReason::CredentialInvalid)
                })?;
            Some((principal, IdentityProof::SharedSecret))
        } else {
            None
        };

        // Conflicting identities across methods → reject (PLAN_AUTH_TRUST §9).
        let candidates: Vec<_> = [mtls_id, bearer_id, secret_id]
            .into_iter()
            .flatten()
            .collect();
        if candidates.is_empty() {
            bail!(
                "missing credentials (Bearer or X-API-Key) ({})",
                DenialReason::Unauthenticated
            );
        }
        let agent_ids: Vec<_> = candidates
            .iter()
            .map(|(p, _)| p.agent_id.as_str())
            .collect();
        if agent_ids.windows(2).any(|w| w[0] != w[1]) {
            bail!(
                "conflicting credentials ({})",
                DenialReason::CredentialInvalid
            );
        }

        // Precedence when identities agree: mTLS → JWT → shared secret.
        let (principal, proof) = candidates.into_iter().next().unwrap();
        ensure_active(&principal)?;
        Ok((principal, proof))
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

fn ensure_active(principal: &Principal) -> Result<()> {
    if !principal.is_active() {
        bail!(
            "principal {} disabled ({})",
            principal.agent_id,
            DenialReason::PrincipalDisabled
        );
    }
    Ok(())
}
