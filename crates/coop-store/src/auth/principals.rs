//! Principal records under `coop:auth:principal:*`.

use super::{now_millis, AuthStore};
use crate::keys;
use anyhow::{anyhow, Context, Result};
use coop_domain::{Principal, PrincipalStatus, Role};
use redis::AsyncCommands;

impl AuthStore {
    pub async fn put_principal(&self, principal: &Principal, status: &str) -> Result<()> {
        let mut conn = self.manager();
        let key = keys::auth_principal(&principal.agent_id);
        let roles = serde_json::to_string(&principal.roles)?;
        let fleet_ids = serde_json::to_string(&principal.fleet_ids)?;
        let now = now_millis();
        redis::pipe()
            .hset(&key, "agent_id", &principal.agent_id)
            .hset(&key, "tenant_id", &principal.tenant_id)
            .hset(&key, "roles_json", roles)
            .hset(&key, "fleet_ids_json", fleet_ids)
            .hset(
                &key,
                "identity_revision",
                principal.identity_revision.to_string(),
            )
            .hset(&key, "status", status)
            .hset(&key, "created_at", &now)
            .sadd(keys::auth_index_principals(), &principal.agent_id)
            .query_async::<()>(&mut conn)
            .await
            .context("put auth principal")?;
        Ok(())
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
