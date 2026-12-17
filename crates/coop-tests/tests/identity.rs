use coop_domain::{AssuranceLevel, IdentityProof, Principal, Role, Scope};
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
        fleet_ids: vec![],
    };
    assert!(reader.authorize(Scope::TaskRead).is_ok());
    assert!(reader.authorize(Scope::TaskExecute).is_err());

    let admin = Principal {
        agent_id: "a".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Admin],
        fleet_ids: vec![],
    };
    assert!(admin.authorize(Scope::TaskExecute).is_err());
    assert!(Role::Admin.grants(Scope::AuditRead));
    assert!(!Role::Admin.grants(Scope::TaskExecute));
    assert!(Role::Admin.grants(Scope::FleetCreate));
    assert!(Role::Operator.grants(Scope::FleetRunStart));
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
fn assurance_independent_of_roles() {
    let admin = Principal {
        agent_id: "a".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Admin],
        fleet_ids: vec![],
    };
    assert_eq!(
        admin.assurance(IdentityProof::SharedSecret),
        AssuranceLevel::Low
    );
    let reader = Principal {
        agent_id: "r".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Reader],
        fleet_ids: vec![],
    };
    assert_eq!(reader.assurance(IdentityProof::Mtls), AssuranceLevel::High);
    assert!(reader
        .authorize_with_assurance(Scope::FleetManage, IdentityProof::Mtls)
        .is_err());
}

/// Shape expected from gateway `GET /whoami` (AuthN + assurance, no skill).
#[test]
fn whoami_introspection_payload() {
    let dir = ApiKeyDirectory::demo();
    let p = dir.authenticate(&bearer("agent-a-demo-key")).unwrap();
    let proof = IdentityProof::SharedSecret;
    let assurance = p.assurance(proof);
    let body = serde_json::json!({
        "agent_id": p.agent_id,
        "tenant_id": p.tenant_id,
        "roles": p.roles,
        "fleet_ids": p.fleet_ids,
        "assurance": assurance.as_str(),
        "trust": assurance.as_str(),
        "proof": proof,
    });
    assert_eq!(body["agent_id"], "agent-a");
    assert_eq!(body["tenant_id"], "tenant-a");
    assert_eq!(body["roles"], serde_json::json!(["operator"]));
    assert_eq!(body["assurance"], "low");
    assert_eq!(body["trust"], "low");
    assert_eq!(body["proof"], "shared_secret");
}

#[test]
fn gateway_service_key_has_procurement_fleet_scope() {
    let dir = ApiKeyDirectory::demo();
    let p = dir.authenticate(&bearer("gateway-service-key")).unwrap();
    assert!(p.has_fleet_scope("procurement"));
    assert!(!p.has_fleet_scope("other"));
}

#[test]
fn unbound_principal_has_no_agent_mapping() {
    let admin = Principal {
        agent_id: String::new(),
        tenant_id: "shared".into(),
        roles: vec![Role::Admin],
        fleet_ids: vec!["procurement".into()],
    };
    assert!(admin.mapped_agent_id().is_none());
    assert!(admin.has_fleet_scope("procurement"));
}
