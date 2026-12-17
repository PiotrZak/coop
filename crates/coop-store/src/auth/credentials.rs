//! Credentials under `coop:auth:credential:*`, linked to principals.

use super::AuthStore;
use crate::crypto::hash_api_key;
use crate::keys;
use anyhow::{anyhow, Context, Result};
use coop_domain::Principal;
use redis::AsyncCommands;

impl AuthStore {
    /// Store inbound API key as SHA-256 → principal, and link on the principal's credential SET.
    pub async fn put_api_credential(
        &self,
        plaintext_key: &str,
        agent_id: &str,
        label: &str,
        status: &str,
    ) -> Result<()> {
        let hash = hash_api_key(plaintext_key);
        let mut conn = self.manager();
        let key = keys::auth_cred_api(&hash);
        let now = super::now_millis();
        let cred_ref = keys::cred_ref_api(&hash);
        redis::pipe()
            .hset(&key, "agent_id", agent_id)
            .hset(&key, "kind", "api")
            .hset(&key, "label", label)
            .hset(&key, "status", status)
            .hset(&key, "created_at", &now)
            .sadd(keys::auth_principal_credentials(agent_id), &cred_ref)
            .query_async::<()>(&mut conn)
            .await
            .context("put auth api credential")?;
        Ok(())
    }

    pub async fn resolve_api_key(&self, plaintext_key: &str) -> Result<Option<Principal>> {
        let hash = hash_api_key(plaintext_key);
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::auth_cred_api(&hash))
            .await
            .context("get auth api credential")?;
        if map.is_empty() {
            return Ok(None);
        }
        let status = map.get("status").map(|s| s.as_str()).unwrap_or("active");
        if matches!(status, "disabled" | "revoked") {
            anyhow::bail!("invalid credentials (credential_invalid)");
        }
        let agent_id = map
            .get("agent_id")
            .ok_or_else(|| anyhow!("credential missing agent_id"))?;
        let principal = self.get_principal(agent_id).await?;
        match principal {
            Some(p) if !p.is_active() => {
                anyhow::bail!("principal {} disabled (principal_disabled)", p.agent_id)
            }
            other => Ok(other),
        }
    }

    pub async fn put_mtls_binding(
        &self,
        subject: &str,
        agent_id: &str,
        status: &str,
    ) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::auth_cred_mtls(subject);
        let cred_ref = keys::cred_ref_mtls(subject);
        redis::pipe()
            .hset(&key, "agent_id", agent_id)
            .hset(&key, "kind", "mtls")
            .hset(&key, "status", status)
            .sadd(keys::auth_principal_credentials(agent_id), &cred_ref)
            .query_async::<()>(&mut conn)
            .await
            .context("put auth mtls credential")?;
        Ok(())
    }

    pub async fn resolve_mtls_subject(&self, subject: &str) -> Result<Option<Principal>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::auth_cred_mtls(subject))
            .await
            .context("get auth mtls credential")?;
        if map.is_empty() {
            let alt = if subject.starts_with("CN=") {
                subject.trim_start_matches("CN=").to_string()
            } else {
                format!("CN={subject}")
            };
            let map2: std::collections::HashMap<String, String> =
                conn.hgetall(keys::auth_cred_mtls(&alt)).await?;
            if map2.is_empty() {
                return Ok(None);
            }
            return self.principal_from_cred_map(&map2).await;
        }
        self.principal_from_cred_map(&map).await
    }

    async fn principal_from_cred_map(
        &self,
        map: &std::collections::HashMap<String, String>,
    ) -> Result<Option<Principal>> {
        let status = map.get("status").map(|s| s.as_str()).unwrap_or("active");
        if matches!(status, "disabled" | "revoked") {
            anyhow::bail!("invalid credentials (credential_invalid)");
        }
        let agent_id = map
            .get("agent_id")
            .ok_or_else(|| anyhow!("mtls credential missing agent_id"))?;
        let principal = self.get_principal(agent_id).await?;
        match principal {
            Some(p) if !p.is_active() => {
                anyhow::bail!("principal {} disabled (principal_disabled)", p.agent_id)
            }
            other => Ok(other),
        }
    }
}
