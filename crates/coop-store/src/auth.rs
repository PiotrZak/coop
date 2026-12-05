//! Principals, hashed API credentials, mTLS bindings.

use crate::client::CoopStore;
use crate::crypto::hash_api_key;
use crate::keys;
use anyhow::{anyhow, Context, Result};
use coop_domain::{Principal, Role};
use redis::AsyncCommands;

impl CoopStore {
    pub async fn put_principal(&self, principal: &Principal, status: &str) -> Result<()> {
        let mut conn = self.conn();
        let key = keys::principal(&principal.agent_id);
        let roles = serde_json::to_string(&principal.roles)?;
        let now = now_millis();
        redis::pipe()
            .hset(&key, "agent_id", &principal.agent_id)
            .hset(&key, "tenant_id", &principal.tenant_id)
            .hset(&key, "roles_json", roles)
            .hset(&key, "status", status)
            .hset(&key, "created_at", &now)
            .sadd(keys::index_principals(), &principal.agent_id)
            .query_async::<()>(&mut conn)
            .await
            .context("put principal")?;
        Ok(())
    }

    pub async fn get_principal(&self, agent_id: &str) -> Result<Option<Principal>> {
        let mut conn = self.conn();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::principal(agent_id))
            .await
            .context("get principal")?;
        if map.is_empty() {
            return Ok(None);
        }
        if map.get("status").map(|s| s.as_str()) == Some("disabled") {
            return Ok(None);
        }
        Ok(Some(principal_from_hash(&map)?))
    }

    /// Store inbound API key as SHA-256 hash → agent_id (never plaintext).
    pub async fn put_api_credential(
        &self,
        plaintext_key: &str,
        agent_id: &str,
        label: &str,
        status: &str,
    ) -> Result<()> {
        let hash = hash_api_key(plaintext_key);
        let mut conn = self.conn();
        let key = keys::cred_api(&hash);
        let now = now_millis();
        redis::pipe()
            .hset(&key, "agent_id", agent_id)
            .hset(&key, "label", label)
            .hset(&key, "status", status)
            .hset(&key, "created_at", &now)
            .query_async::<()>(&mut conn)
            .await
            .context("put api credential")?;
        Ok(())
    }

    pub async fn resolve_api_key(&self, plaintext_key: &str) -> Result<Option<Principal>> {
        let hash = hash_api_key(plaintext_key);
        let mut conn = self.conn();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::cred_api(&hash))
            .await
            .context("get api credential")?;
        if map.is_empty() {
            return Ok(None);
        }
        if map.get("status").map(|s| s.as_str()) == Some("disabled") {
            return Ok(None);
        }
        let agent_id = map
            .get("agent_id")
            .ok_or_else(|| anyhow!("credential missing agent_id"))?;
        self.get_principal(agent_id).await
    }

    pub async fn put_mtls_binding(
        &self,
        subject: &str,
        agent_id: &str,
        status: &str,
    ) -> Result<()> {
        let mut conn = self.conn();
        let key = keys::cred_mtls(subject);
        redis::pipe()
            .hset(&key, "agent_id", agent_id)
            .hset(&key, "status", status)
            .query_async::<()>(&mut conn)
            .await
            .context("put mtls binding")?;
        Ok(())
    }

    pub async fn resolve_mtls_subject(&self, subject: &str) -> Result<Option<Principal>> {
        let mut conn = self.conn();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::cred_mtls(subject))
            .await
            .context("get mtls binding")?;
        if map.is_empty() {
            let alt = if subject.starts_with("CN=") {
                subject.trim_start_matches("CN=").to_string()
            } else {
                format!("CN={subject}")
            };
            let map2: std::collections::HashMap<String, String> =
                conn.hgetall(keys::cred_mtls(&alt)).await?;
            if map2.is_empty() {
                return Ok(None);
            }
            return self.principal_from_mtls_map(&map2).await;
        }
        self.principal_from_mtls_map(&map).await
    }

    async fn principal_from_mtls_map(
        &self,
        map: &std::collections::HashMap<String, String>,
    ) -> Result<Option<Principal>> {
        if map.get("status").map(|s| s.as_str()) == Some("disabled") {
            return Ok(None);
        }
        let agent_id = map
            .get("agent_id")
            .ok_or_else(|| anyhow!("mtls binding missing agent_id"))?;
        self.get_principal(agent_id).await
    }

    pub async fn principal_count(&self) -> Result<usize> {
        let mut conn = self.conn();
        let n: usize = conn.scard(keys::index_principals()).await?;
        Ok(n)
    }
}

fn principal_from_hash(map: &std::collections::HashMap<String, String>) -> Result<Principal> {
    let agent_id = map
        .get("agent_id")
        .cloned()
        .ok_or_else(|| anyhow!("principal missing agent_id"))?;
    let tenant_id = map
        .get("tenant_id")
        .cloned()
        .ok_or_else(|| anyhow!("principal missing tenant_id"))?;
    let roles_raw = map
        .get("roles_json")
        .cloned()
        .unwrap_or_else(|| "[]".into());
    let roles: Vec<Role> = serde_json::from_str(&roles_raw).context("roles_json")?;
    Ok(Principal {
        agent_id,
        tenant_id,
        roles,
    })
}

fn now_millis() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "0".into())
}
