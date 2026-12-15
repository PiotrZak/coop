use coop_domain::{IdentityProof, Principal, Role, Scope, TrustScore};
use coop_identity::{ApiKeyDirectory, IdentityAuth};
use coop_registry::for_skill;
use http::header::{HeaderMap, HeaderValue, AUTHORIZATION};

fn bearer(key: &str) -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {key}")).unwrap(),
    );
    h
}

#[tokio::test]
async fn operator_ok_reader_denied_admin_not_act() {
    let auth = IdentityAuth::new(ApiKeyDirectory::demo(), None, None);
    auth.authenticate_and_authorize(&bearer("agent-a-demo-key"), Scope::TaskExecute)
        .await
        .unwrap();
    auth.authenticate_and_authorize(&bearer("agent-a-demo-key"), Scope::TaskRead)
        .await
        .unwrap();

    let reader = Principal {
        agent_id: "r".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Reader],
    };
    assert!(reader.authorize(Scope::TaskRead).is_ok());
    assert!(reader.authorize(Scope::TaskExecute).is_err());

    let admin = Principal {
        agent_id: "a".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Admin],
    };
    assert!(admin.authorize(Scope::TaskExecute).is_err());
    assert!(Role::Admin.grants(Scope::AuditRead));
    assert!(!Role::Admin.grants(Scope::TaskExecute));
}

#[test]
fn skill_convention() {
    assert_eq!(for_skill("task.read").unwrap(), Scope::TaskRead);
    assert_eq!(for_skill("agent.consult").unwrap(), Scope::AgentConsult);
    assert_eq!(for_skill("peer.message").unwrap(), Scope::ToolInvoke);
    assert_eq!(for_skill("task.execute").unwrap(), Scope::TaskExecute);
    assert_eq!(for_skill("agent.register").unwrap(), Scope::AgentRegister);
}

#[test]
fn trust_bands() {
    let reader = Principal {
        agent_id: "r".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Reader],
    };
    assert_eq!(
        reader.trust_score(IdentityProof::SharedSecret),
        TrustScore::Low
    );
}

/// Shape expected from gateway `GET /whoami` (AuthN + trust, no skill).
#[test]
fn whoami_introspection_payload() {
    let dir = ApiKeyDirectory::demo();
    let p = dir.authenticate(&bearer("agent-a-demo-key")).unwrap();
    let proof = IdentityProof::SharedSecret;
    let trust = p.trust_score(proof);
    let body = serde_json::json!({
        "agent_id": p.agent_id,
        "tenant_id": p.tenant_id,
        "roles": p.roles,
        "trust": trust.as_str(),
        "proof": proof,
    });
    assert_eq!(body["agent_id"], "agent-a");
    assert_eq!(body["tenant_id"], "tenant-a");
    assert_eq!(body["roles"], serde_json::json!(["operator"]));
    assert_eq!(body["trust"], "medium");
    assert_eq!(body["proof"], "shared_secret");
}
