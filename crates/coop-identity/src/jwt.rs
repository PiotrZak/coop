//! OAuth2 + OpenID Connect JWT AuthN (HS256 secret or JWKS).
//!
//! JWT validates iss/aud/sig/exp only. Authority comes from the Identity directory
//! mapped by `sub` — token role claims are not authoritative (PLAN_AUTH_TRUST).

use anyhow::{anyhow, bail, Context, Result};
use coop_domain::IdentityProof;
use jsonwebtoken::jwk::Jwk;
use jsonwebtoken::{decode, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use std::env;

#[derive(Clone)]
pub struct JwtAuth {
    issuer: String,
    audience: String,
    keys: Vec<DecodingKey>,
    alg: Algorithm,
}

#[derive(Debug, Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    nonce: Option<String>,
    #[serde(default)]
    token_use: Option<String>,
    #[serde(default)]
    amr: Option<Vec<String>>,
    #[serde(default)]
    auth_time: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Jwks {
    keys: Vec<serde_json::Value>,
}

/// Validated JWT subject + proof (no Principal — map via Identity directory).
#[derive(Debug, Clone)]
pub struct ValidatedJwt {
    pub subject: String,
    pub proof: IdentityProof,
    pub issuer: String,
}

impl JwtAuth {
    /// `COOP_OIDC_ISSUER` + (`COOP_OIDC_HS256_SECRET` or `COOP_OIDC_JWKS_URL` / JWKS at issuer).
    pub async fn from_env() -> Result<Option<Self>> {
        let Ok(issuer) = env::var("COOP_OIDC_ISSUER") else {
            return Ok(None);
        };
        if issuer.trim().is_empty() {
            return Ok(None);
        }
        let audience = env::var("COOP_OIDC_AUDIENCE").unwrap_or_else(|_| "coop-gateway".into());

        if let Ok(secret) = env::var("COOP_OIDC_HS256_SECRET") {
            if !secret.is_empty() {
                return Ok(Some(Self {
                    issuer,
                    audience,
                    keys: vec![DecodingKey::from_secret(secret.as_bytes())],
                    alg: Algorithm::HS256,
                }));
            }
        }

        let jwks_url = env::var("COOP_OIDC_JWKS_URL")
            .unwrap_or_else(|_| format!("{}/.well-known/jwks.json", issuer.trim_end_matches('/')));
        let keys = fetch_jwks_keys(&jwks_url)
            .await
            .with_context(|| format!("load JWKS from {jwks_url}"))?;
        if keys.is_empty() {
            bail!("JWKS at {jwks_url} contained no usable keys");
        }
        Ok(Some(Self {
            issuer,
            audience,
            keys,
            alg: Algorithm::RS256,
        }))
    }

    /// Test / local helper: single HS256 secret.
    pub fn hs256(issuer: impl Into<String>, audience: impl Into<String>, secret: &[u8]) -> Self {
        Self {
            issuer: issuer.into(),
            audience: audience.into(),
            keys: vec![DecodingKey::from_secret(secret)],
            alg: Algorithm::HS256,
        }
    }

    pub fn audience(&self) -> &str {
        &self.audience
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// Validate signature / iss / aud / exp. Does **not** invent roles from claims.
    pub fn validate(&self, token: &str) -> Result<ValidatedJwt> {
        let mut validation = Validation::new(self.alg);
        validation.set_issuer(&[&self.issuer]);
        validation.set_audience(&[&self.audience]);

        let mut last_err = None;
        let data = {
            let mut decoded = None;
            for key in &self.keys {
                match decode::<Claims>(token, key, &validation) {
                    Ok(d) => {
                        decoded = Some(d);
                        break;
                    }
                    Err(e) => last_err = Some(e),
                }
            }
            decoded.ok_or_else(|| {
                anyhow!(
                    "JWT validation failed: {}",
                    last_err
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "no keys".into())
                )
            })?
        };

        let claims = data.claims;
        let proof = classify_proof(&claims);
        Ok(ValidatedJwt {
            subject: claims.sub,
            proof,
            issuer: self.issuer.clone(),
        })
    }
}

fn classify_proof(claims: &Claims) -> IdentityProof {
    let token_use = claims.token_use.as_deref().unwrap_or("");
    let scope = claims.scope.as_deref().unwrap_or("");
    let oidc = token_use == "id_token"
        || claims.nonce.is_some()
        || claims.auth_time.is_some()
        || claims.amr.is_some()
        || scope.split_whitespace().any(|s| s == "openid");
    if oidc {
        IdentityProof::OpenIdConnect
    } else {
        IdentityProof::OAuth2
    }
}

fn looks_like_jwt(token: &str) -> bool {
    let mut parts = token.split('.');
    parts.next().is_some()
        && parts.next().is_some()
        && parts.next().is_some()
        && parts.next().is_none()
}

pub(crate) fn is_jwt_bearer(token: &str) -> bool {
    looks_like_jwt(token)
}

async fn fetch_jwks_keys(url: &str) -> Result<Vec<DecodingKey>> {
    let jwks: Jwks = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .context("JWKS HTTP request")?
        .error_for_status()
        .context("JWKS HTTP status")?
        .json()
        .await
        .context("JWKS JSON")?;

    let mut keys = Vec::new();
    for jwk_val in jwks.keys {
        let jwk: Jwk = match serde_json::from_value(jwk_val) {
            Ok(j) => j,
            Err(e) => {
                tracing::warn!(error = %e, "skipping unparseable JWKS key");
                continue;
            }
        };
        match DecodingKey::from_jwk(&jwk) {
            Ok(k) => keys.push(k),
            Err(e) => tracing::warn!(error = %e, "skipping JWKS key"),
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{encode, EncodingKey, Header};

    #[derive(serde::Serialize)]
    struct TestClaims {
        sub: String,
        iss: String,
        aud: String,
        exp: usize,
    }

    #[test]
    fn rejects_wrong_audience() {
        let auth = JwtAuth::hs256("https://issuer.test", "coop-gateway", b"secret");
        let claims = TestClaims {
            sub: "agent-a".into(),
            iss: "https://issuer.test".into(),
            aud: "wrong-aud".into(),
            exp: usize::MAX / 2,
        };
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(b"secret"),
        )
        .unwrap();
        let err = auth.validate(&token).unwrap_err().to_string();
        assert!(
            err.to_ascii_lowercase().contains("aud")
                || err.to_ascii_lowercase().contains("audience")
                || err.contains("JWT validation failed"),
            "err={err}"
        );
    }

    #[test]
    fn accepts_matching_audience() {
        let auth = JwtAuth::hs256("https://issuer.test", "coop-gateway", b"secret");
        let claims = TestClaims {
            sub: "agent-a".into(),
            iss: "https://issuer.test".into(),
            aud: "coop-gateway".into(),
            exp: usize::MAX / 2,
        };
        let token = encode(
            &Header::default(),
            &claims,
            &EncodingKey::from_secret(b"secret"),
        )
        .unwrap();
        let v = auth.validate(&token).unwrap();
        assert_eq!(v.subject, "agent-a");
    }
}
