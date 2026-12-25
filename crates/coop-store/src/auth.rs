//! Auth persistence layer — principals + credentials under `coop:auth:*`.
//!
//! Credentials always link both ways:
//! - credential → `agent_id` (fast AuthN lookup)
//! - principal → SET of credential refs (`api:{hash}` / `mtls:{subject}`)

use crate::crypto::{generate_api_key, hash_api_key};
use crate::keys;
use crate::records::AuditEvent;
use crate::store::CoopStore;
use anyhow::{anyhow, bail, Context, Result};
use async_trait::async_trait;
use coop_domain::{Principal, PrincipalStatus, Role};
use coop_identity::{MtlsLookup, SharedSecretLookup};
use redis::AsyncCommands;

/// Result of minting an API key (plaintext returned once to the caller).
#[derive(Debug, Clone)]
pub struct MintedApiKey {
    pub plaintext: String,
    pub hash: String,
    pub cred_ref: String,
    pub identity_revision: u64,
}

#[async_trait]
impl SharedSecretLookup for CoopStore {
    async fn lookup(&self, token: &str) -> Result<Option<Principal>> {
        self.resolve_api_key(token).await
    }

    async fn by_agent_id(&self, agent_id: &str) -> Result<Option<Principal>> {
        self.get_principal(agent_id).await
    }
}

#[async_trait]
impl MtlsLookup for CoopStore {
    async fn lookup_subject(&self, subject_or_cn: &str) -> Result<Option<Principal>> {
        self.resolve_mtls_subject(subject_or_cn).await
    }
}

impl CoopStore {
    // ── Credentials ────────────────────────────────────────────────────

    /// Store inbound API key as SHA-256 → principal, and link on the principal's credential SET.
    pub async fn put_api_credential(
        &self,
        plaintext_key: &str,
        agent_id: &str,
        label: &str,
        status: &str,
    ) -> Result<()> {
        let hash = hash_api_key(plaintext_key);
        self.put_api_credential_hash(&hash, agent_id, label, status)
            .await
    }

    async fn put_api_credential_hash(
        &self,
        hash: &str,
        agent_id: &str,
        label: &str,
        status: &str,
    ) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::auth_cred_api(hash);
        let now = crate::now_millis();
        let cred_ref = keys::cred_ref_api(hash);
        redis::pipe()
            .hset(&key, "agent_id", agent_id)
            .hset(&key, "principal_id", agent_id)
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

    /// Generate a key, store hash only, bump principal `identity_revision`.
    pub async fn mint_api_credential(&self, agent_id: &str, label: &str) -> Result<MintedApiKey> {
        if self.get_principal(agent_id).await?.is_none() {
            bail!("principal_not_found: {agent_id}");
        }
        let plaintext = generate_api_key();
        let hash = hash_api_key(&plaintext);
        self.put_api_credential_hash(&hash, agent_id, label, "active")
            .await?;
        let identity_revision = self.bump_identity_revision(agent_id).await?;
        Ok(MintedApiKey {
            plaintext,
            hash: hash.clone(),
            cred_ref: keys::cred_ref_api(&hash),
            identity_revision,
        })
    }

    /// Mark API credential revoked and bump principal revision. Returns `agent_id`.
    pub async fn revoke_api_credential(&self, hash: &str) -> Result<String> {
        let mut conn = self.manager();
        let key = keys::auth_cred_api(hash);
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(&key)
            .await
            .context("get auth api credential for revoke")?;
        if map.is_empty() {
            bail!("credential_not_found");
        }
        let agent_id = map
            .get("agent_id")
            .cloned()
            .ok_or_else(|| anyhow!("credential missing agent_id"))?;
        let now = crate::now_millis();
        redis::pipe()
            .hset(&key, "status", "revoked")
            .hset(&key, "revoked_at", &now)
            .query_async::<()>(&mut conn)
            .await
            .context("revoke auth api credential")?;
        let identity_revision = self.bump_identity_revision(&agent_id).await?;
        let _ = self
            .append_audit(&AuditEvent {
                actor_id: agent_id.clone(),
                action: "identity.credential.revoked".into(),
                identity_revision: Some(identity_revision),
                payload_json: Some(
                    serde_json::json!({ "cred": format!("api:{hash}") }).to_string(),
                ),
                ..Default::default()
            })
            .await;
        Ok(agent_id)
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
        self.principal_from_cred_map(&map).await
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
            .ok_or_else(|| anyhow!("credential missing agent_id"))?;
        let principal = self.get_principal(agent_id).await?;
        match principal {
            Some(p) if !p.is_active() => {
                anyhow::bail!("principal {} disabled (principal_disabled)", p.agent_id)
            }
            other => Ok(other),
        }
    }

    // ── Principals ─────────────────────────────────────────────────────

    /// Create a new principal (`identity_revision = 1`). Fails if already present.
    pub async fn create_principal(&self, principal: &Principal, status: &str) -> Result<Principal> {
        if self.get_principal(&principal.agent_id).await?.is_some() {
            bail!("principal_exists: {}", principal.agent_id);
        }
        let mut p = principal.clone();
        p.identity_revision = 1;
        self.write_principal(&p, status, true).await?;
        Ok(p)
    }

    /// Replace principal fields and bump `identity_revision`.
    pub async fn update_principal(&self, principal: &Principal, status: &str) -> Result<Principal> {
        let existing = self
            .get_principal(&principal.agent_id)
            .await?
            .ok_or_else(|| anyhow!("principal_not_found: {}", principal.agent_id))?;
        let mut p = principal.clone();
        p.identity_revision = existing.identity_revision.saturating_add(1);
        self.write_principal(&p, status, false).await?;
        Ok(p)
    }

    /// Persist principal as given (seed / low-level). Prefer create/update for admin path.
    pub async fn put_principal(&self, principal: &Principal, status: &str) -> Result<()> {
        self.write_principal(principal, status, true).await
    }

    async fn write_principal(
        &self,
        principal: &Principal,
        status: &str,
        set_created: bool,
    ) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::auth_principal(&principal.agent_id);
        let grants_key = keys::auth_principal_fleet_grants(&principal.agent_id);
        let roles = serde_json::to_string(&principal.roles)?;
        let now = crate::now_millis();
        let need_created = if set_created {
            let created: Option<String> = conn.hget(&key, "created_at").await.ok().flatten();
            created.is_none()
        } else {
            false
        };
        let mut pipe = redis::pipe();
        pipe.hset(&key, "agent_id", &principal.agent_id)
            .hset(&key, "tenant_id", &principal.tenant_id)
            .hset(&key, "roles_json", roles)
            .hset(
                &key,
                "identity_revision",
                principal.identity_revision.to_string(),
            )
            .hset(&key, "status", status)
            .hset(&key, "updated_at", &now)
            .sadd(keys::auth_index_principals(), &principal.agent_id)
            .del(&grants_key);
        for fleet_id in &principal.fleet_ids {
            pipe.sadd(&grants_key, fleet_id);
        }
        if need_created {
            pipe.hset(&key, "created_at", &now);
        }
        pipe.query_async::<()>(&mut conn)
            .await
            .context("put auth principal")?;

        let _ = self
            .append_audit(&AuditEvent {
                actor_id: principal.agent_id.clone(),
                action: "identity.principal.updated".into(),
                identity_revision: Some(principal.identity_revision),
                ..Default::default()
            })
            .await;
        Ok(())
    }

    /// Atomically bump `identity_revision`; returns new revision.
    pub async fn bump_identity_revision(&self, agent_id: &str) -> Result<u64> {
        let mut p = self
            .get_principal(agent_id)
            .await?
            .ok_or_else(|| anyhow!("principal_not_found: {agent_id}"))?;
        let status = if p.is_active() { "active" } else { "disabled" };
        p.identity_revision = p.identity_revision.saturating_add(1);
        self.write_principal(&p, status, false).await?;
        Ok(p.identity_revision)
    }

    pub async fn list_fleet_grants(&self, agent_id: &str) -> Result<Vec<String>> {
        let mut conn = self.manager();
        let grants: Vec<String> = conn
            .smembers(keys::auth_principal_fleet_grants(agent_id))
            .await
            .unwrap_or_default();
        Ok(grants)
    }

    pub async fn get_principal(&self, agent_id: &str) -> Result<Option<Principal>> {
        let mut conn = self.manager();
        let map: std::collections::HashMap<String, String> = conn
            .hgetall(keys::auth_principal(agent_id))
            .await
            .context("get auth principal")?;
        if map.is_empty() {
            return Ok(None);
        }
        let agent_id_val = map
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
        let fleet_ids: Vec<String> = conn
            .smembers(keys::auth_principal_fleet_grants(agent_id))
            .await
            .unwrap_or_default();
        let status = if map.get("status").map(|s| s.as_str()) == Some("disabled") {
            PrincipalStatus::Disabled
        } else {
            PrincipalStatus::Active
        };
        Ok(Some(Principal {
            agent_id: agent_id_val,
            tenant_id,
            roles,
            fleet_ids,
            status,
            identity_revision: map
                .get("identity_revision")
                .and_then(|r| r.parse().ok())
                .unwrap_or(0),
        }))
    }

    pub async fn principal_count(&self) -> Result<usize> {
        let mut conn = self.manager();
        let n: usize = conn.scard(keys::auth_index_principals()).await?;
        Ok(n)
    }

    /// Credential refs linked to this principal (`api:…` / `mtls:…`).
    pub async fn list_credential_refs(&self, agent_id: &str) -> Result<Vec<String>> {
        let mut conn = self.manager();
        let refs: Vec<String> = conn
            .smembers(keys::auth_principal_credentials(agent_id))
            .await
            .context("list principal credentials")?;
        Ok(refs)
    }
}
