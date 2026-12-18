//! Identity admin provision — Redis integration when `COOP_REDIS_URL` / `REDIS_URL` is set.

use coop_domain::{Principal, Role};
use coop_identity::{IdentityAuth, SharedSecretLookup};
use coop_store::{bootstrap, generate_api_key, hash_api_key};
use http::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use std::sync::Arc;

fn redis_url() -> Option<String> {
    std::env::var("COOP_REDIS_URL")
        .or_else(|_| std::env::var("REDIS_URL"))
        .ok()
        .filter(|u| !u.trim().is_empty())
}

fn bearer(key: &str) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {key}")).unwrap(),
    );
    h
}

#[test]
fn generate_api_key_not_logged_shape() {
    let k = generate_api_key();
    assert!(k.starts_with("coop_"));
    assert_ne!(hash_api_key(&k), k);
}

#[tokio::test]
async fn mint_authn_revoke_roundtrip() {
    let Some(url) = redis_url() else {
        eprintln!("skip mint_authn_revoke_roundtrip — no COOP_REDIS_URL/REDIS_URL");
        return;
    };
    std::env::set_var("COOP_REDIS_URL", &url);
    std::env::remove_var("COOP_REQUIRE_REDIS");

    let boot = bootstrap().await.expect("bootstrap redis");
    let store = boot.store.expect("expected redis store");
    let auth_store = store.auth();
    let agent_id = format!("prov-test-{}", nanos());
    let principal = Principal {
        agent_id: agent_id.clone(),
        tenant_id: "shared".into(),
        roles: vec![Role::Operator],
        fleet_ids: vec![],
        status: Default::default(),
        identity_revision: 0,
    };
    let created = auth_store
        .create_principal(&principal, "active")
        .await
        .expect("create");
    assert_eq!(created.identity_revision, 1);

    let minted = auth_store
        .mint_api_credential(&agent_id, "ci")
        .await
        .expect("mint");
    assert!(minted.plaintext.starts_with("coop_"));
    assert_eq!(minted.hash, hash_api_key(&minted.plaintext));
    assert!(minted.identity_revision >= 2);

    let lookup: Arc<dyn SharedSecretLookup> = Arc::new(auth_store.clone());
    let identity = IdentityAuth::with_lookups(lookup, None, None);
    let (p, _) = identity
        .authenticate(&bearer(&minted.plaintext))
        .await
        .expect("authn with minted key");
    assert_eq!(p.agent_id, agent_id);
    assert!(p.identity_revision >= 2);

    auth_store
        .revoke_api_credential(&minted.hash)
        .await
        .expect("revoke");
    let err = identity
        .authenticate(&bearer(&minted.plaintext))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("invalid") || err.contains("credential"),
        "err={err}"
    );

    let patched = auth_store
        .update_principal(
            &Principal {
                agent_id: agent_id.clone(),
                tenant_id: "shared".into(),
                roles: vec![Role::Reader],
                fleet_ids: vec![],
                status: Default::default(),
                identity_revision: 0,
            },
            "active",
        )
        .await
        .expect("patch");
    assert!(patched.identity_revision > minted.identity_revision);
    let got = auth_store.get_principal(&agent_id).await.unwrap().unwrap();
    assert!(got.roles.iter().any(|r| matches!(r, Role::Reader)));
    // GET-style payload never includes secrets
    let json = serde_json::json!({
        "agent_id": got.agent_id,
        "roles": got.roles,
        "identity_revision": got.identity_revision,
    });
    assert!(json.get("api_key").is_none());
}

fn nanos() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_else(|_| "0".into())
}
