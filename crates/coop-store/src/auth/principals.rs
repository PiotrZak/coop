//! Principal records under `coop:auth:principal:*`.

use super::{now_millis, AuthStore};
use crate::audit::{AuditEvent, AuditStore};
use crate::keys;
use anyhow::{anyhow, bail, Context, Result};
use coop_domain::{Principal, PrincipalStatus, Role};
use redis::AsyncCommands;

impl AuthStore {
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
        let fleet_ids = serde_json::to_string(&principal.fleet_ids)?;
        let now = now_millis();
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
            // Migration mirror — fleet_grants SET is authoritative for AuthN reads.
            .hset(&key, "fleet_ids_json", fleet_ids)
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

        let _ = AuditStore::from_manager(self.manager())
            .append(&AuditEvent {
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

    /// Add a scoped fleet grant (Service/Admin). Bumps `identity_revision`.
    pub async fn add_fleet_grant(&self, agent_id: &str, fleet_id: &str) -> Result<u64> {
        let mut p = self
            .get_principal(agent_id)
            .await?
            .ok_or_else(|| anyhow!("principal_not_found: {agent_id}"))?;
        if !p.fleet_ids.iter().any(|id| id == fleet_id) {
            p.fleet_ids.push(fleet_id.to_string());
        }
        let status = if p.is_active() { "active" } else { "disabled" };
        p.identity_revision = p.identity_revision.saturating_add(1);
        self.write_principal(&p, status, false).await?;
        Ok(p.identity_revision)
    }

    /// Remove a scoped fleet grant. Bumps `identity_revision`.
    pub async fn remove_fleet_grant(&self, agent_id: &str, fleet_id: &str) -> Result<u64> {
        let mut p = self
            .get_principal(agent_id)
            .await?
            .ok_or_else(|| anyhow!("principal_not_found: {agent_id}"))?;
        p.fleet_ids.retain(|id| id != fleet_id);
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
        if !grants.is_empty() {
            return Ok(grants);
        }
        // Dual-read legacy JSON blob.
        Ok(self
            .get_principal(agent_id)
            .await?
            .map(|p| p.fleet_ids)
            .unwrap_or_default())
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
        let mut principal = principal_from_hash(&map)?;
        // Prefer fleet_grants SET when present.
        let grants: Vec<String> = conn
            .smembers(keys::auth_principal_fleet_grants(agent_id))
            .await
            .unwrap_or_default();
        if !grants.is_empty() {
            principal.fleet_ids = grants;
        }
        if map.get("status").map(|s| s.as_str()) == Some("disabled") {
            principal.status = PrincipalStatus::Disabled;
        }
        Ok(Some(principal))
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

pub(super) fn principal_from_hash(
    map: &std::collections::HashMap<String, String>,
) -> Result<Principal> {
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
    let fleet_ids: Vec<String> = map
        .get("fleet_ids_json")
        .map(|raw| serde_json::from_str(raw).context("fleet_ids_json"))
        .transpose()?
        .unwrap_or_default();
    Ok(Principal {
        agent_id,
        tenant_id,
        roles,
        fleet_ids,
        status: PrincipalStatus::Active,
        identity_revision: map
            .get("identity_revision")
            .and_then(|r| r.parse().ok())
            .unwrap_or(0),
    })
}
