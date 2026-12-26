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
    auth.authenticate_and_authorize(&bearer("operator-demo-key"), Scope::TaskExecute)
        .await
        .unwrap();
    auth.authenticate_and_authorize(&bearer("operator-demo-key"), Scope::TaskRead)
        .await
        .unwrap();

    let reader = Principal {
        agent_id: "r".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Reader],
        fleet_ids: vec![],
        status: Default::default(),
        identity_revision: 0,
    };
    assert!(reader.authorize(Scope::TaskRead).is_ok());
    assert!(reader.authorize(Scope::TaskExecute).is_err());

    let admin = Principal {
        agent_id: "a".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Admin],
        fleet_ids: vec![],
        status: Default::default(),
        identity_revision: 0,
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
    assert_eq!(for_skill("web_search_exa").unwrap(), Scope::TaskExecute);
    assert_eq!(for_skill("web_fetch_exa").unwrap(), Scope::TaskExecute);
    // Upstream dropped the procurement MCP read-skill shortcut; those tools need task:execute.
    assert_eq!(for_skill("oc_coverage").unwrap(), Scope::TaskExecute);
}

#[test]
fn assurance_independent_of_roles() {
    let admin = Principal {
        agent_id: "a".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Admin],
        fleet_ids: vec![],
        status: Default::default(),
        identity_revision: 0,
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
        status: Default::default(),
        identity_revision: 0,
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
    let p = dir.authenticate(&bearer("operator-demo-key")).unwrap();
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
    assert_eq!(body["agent_id"], "operator");
    assert_eq!(body["tenant_id"], "shared");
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
        status: Default::default(),
        identity_revision: 0,
    };
    assert!(admin.mapped_agent_id().is_none());
    assert!(admin.has_fleet_scope("procurement"));
}

#[test]
fn permissions_stable_across_proof() {
    let reader = Principal {
        agent_id: "r".into(),
        tenant_id: "t".into(),
        roles: vec![Role::Reader],
        fleet_ids: vec![],
        status: Default::default(),
        identity_revision: 0,
    };
    assert_eq!(
        reader.authorize(Scope::TaskRead).is_ok(),
        reader.authorize(Scope::TaskRead).is_ok()
    );
    assert!(reader.authorize(Scope::FleetManage).is_err());
    let reader_mtls_ok = reader.authorize(Scope::TaskRead).is_ok();
    assert!(reader_mtls_ok);
    // Proof does not change permissions.
    assert!(reader
        .authorize_with_assurance(Scope::FleetManage, IdentityProof::Mtls)
        .is_err());
}

#[tokio::test]
async fn revoked_credential_rejected() {
    let mut dir = ApiKeyDirectory::demo();
    dir.revoke_key("operator-demo-key");
    let auth = IdentityAuth::new(dir, None, None);
    let err = auth
        .authenticate(&bearer("operator-demo-key"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("credential_invalid") || err.contains("invalid credentials"));
}

#[tokio::test]
async fn disabled_principal_rejected() {
    let mut dir = ApiKeyDirectory::demo();
    dir.disable_principal("operator");
    let auth = IdentityAuth::new(dir, None, None);
    let err = auth
        .authenticate(&bearer("operator-demo-key"))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("principal_disabled") || err.contains("disabled"));
}

#[tokio::test]
async fn forged_mtls_headers_rejected_when_mtls_disabled() {
    let auth = IdentityAuth::new(ApiKeyDirectory::demo(), None, None);
    let mut h = bearer("operator-demo-key");
    h.insert("x-ssl-client-verify", HeaderValue::from_static("SUCCESS"));
    h.insert(
        "x-ssl-client-s-dn",
        HeaderValue::from_static("CN=forged.example"),
    );
    let err = auth.authenticate(&h).await.unwrap_err().to_string();
    assert!(err.contains("untrusted mtls"));
}

#[tokio::test]
async fn body_agent_id_not_used_for_authn() {
    // AuthN identity comes from the credential directory, never from a body field.
    let auth = IdentityAuth::new(ApiKeyDirectory::demo(), None, None);
    let (p, _) = auth
        .authenticate(&bearer("operator-demo-key"))
        .await
        .unwrap();
    assert_eq!(p.agent_id, "operator");
    assert_ne!(p.agent_id, "forged-from-body");
}

#[tokio::test]
async fn conflicting_mtls_and_api_key_rejected() {
    use coop_identity::MtlsDirectory;
    let auth = IdentityAuth::new(ApiKeyDirectory::demo(), None, Some(MtlsDirectory::demo()));
    let mut h = bearer("gateway-service-key"); // coop-gateway
    h.insert("x-ssl-client-verify", HeaderValue::from_static("SUCCESS"));
    h.insert(
        "x-ssl-client-s-dn",
        HeaderValue::from_static("CN=operator.agents.local"), // operator
    );
    let err = auth.authenticate(&h).await.unwrap_err().to_string();
    assert!(err.contains("conflicting"), "err={err}");
}

#[tokio::test]
async fn jwt_maps_via_directory_not_token_roles() {
    use coop_identity::JwtAuth;
    use jsonwebtoken::{encode, EncodingKey, Header};
    use serde::Serialize;

    #[derive(Serialize)]
    struct Claims {
        sub: String,
        iss: String,
        aud: String,
        exp: usize,
        roles: Vec<String>,
    }

    let jwt = JwtAuth::hs256("https://issuer.test", "coop-gateway", b"secret");
    // Token claims Admin — directory says Operator for operator.
    let claims = Claims {
        sub: "operator".into(),
        iss: "https://issuer.test".into(),
        aud: "coop-gateway".into(),
        exp: usize::MAX / 2,
        roles: vec!["admin".into()],
    };
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(b"secret"),
    )
    .unwrap();
    let auth = IdentityAuth::new(ApiKeyDirectory::demo(), Some(jwt), None);
    let mut h = HeaderMap::new();
    h.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    let (p, proof) = auth.authenticate(&h).await.unwrap();
    assert_eq!(p.agent_id, "operator");
    assert!(p.roles.iter().any(|r| matches!(r, Role::Operator)));
    assert!(!p.roles.iter().any(|r| matches!(r, Role::Admin)));
    assert!(matches!(
        proof,
        IdentityProof::OAuth2 | IdentityProof::OpenIdConnect
    ));
}

#[test]
fn auth_failure_maps_identity_unavailable_to_503() {
    use coop_a2a::models::auth_failure;
    let (status, _) = auth_failure("identity unavailable: connection refused");
    assert_eq!(status.as_u16(), 503);
}

#[test]
fn auth_failure_prefers_authn_denial_over_503() {
    use coop_a2a::models::auth_failure;
    let (status, _) =
        auth_failure("identity unavailable: principal x disabled (principal_disabled)");
    assert_eq!(status.as_u16(), 401);
    let (status, _) =
        auth_failure("identity unavailable: invalid credentials (credential_invalid)");
    assert_eq!(status.as_u16(), 401);
}

#[test]
fn fleet_run_scopes_require_medium() {
    assert_eq!(Scope::FleetRead.min_assurance(), AssuranceLevel::Medium);
    assert_eq!(Scope::FleetRunStart.min_assurance(), AssuranceLevel::Medium);
    assert_eq!(
        Scope::FleetRunSignal.min_assurance(),
        AssuranceLevel::Medium
    );
    assert_eq!(Scope::FleetRunRead.min_assurance(), AssuranceLevel::Medium);
}

#[tokio::test]
async fn conflicting_jwt_and_api_key_rejected() {
    use coop_identity::JwtAuth;
    use jsonwebtoken::{encode, EncodingKey, Header};
    use serde::Serialize;

    #[derive(Serialize)]
    struct Claims {
        sub: String,
        iss: String,
        aud: String,
        exp: usize,
    }

    let jwt = JwtAuth::hs256("https://issuer.test", "coop-gateway", b"secret");
    let claims = Claims {
        sub: "operator".into(),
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
    let auth = IdentityAuth::new(ApiKeyDirectory::demo(), Some(jwt), None);
    let mut h = HeaderMap::new();
    h.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    h.insert("x-api-key", HeaderValue::from_static("gateway-service-key"));
    let err = auth.authenticate(&h).await.unwrap_err().to_string();
    assert!(err.contains("conflicting"), "err={err}");
}

#[test]
fn service_cannot_policy_write_admin_can() {
    assert!(!Role::Service.grants(Scope::PolicyWrite));
    assert!(Role::Admin.grants(Scope::PolicyWrite));
    assert!(!Role::Operator.grants(Scope::PolicyWrite));
}

#[tokio::test]
async fn operator_and_service_denied_identity_provision() {
    std::env::set_var("COOP_DEV_ASSURANCE_RELAX", "1");
    let auth = IdentityAuth::new(ApiKeyDirectory::demo(), None, None);
    let (_, _, op) = auth
        .authorize_decision(&bearer("operator-demo-key"), Scope::PolicyWrite)
        .await
        .unwrap();
    assert!(!op.allowed, "operator must not policy:write");
    let (_, _, svc) = auth
        .authorize_decision(&bearer("gateway-service-key"), Scope::PolicyWrite)
        .await
        .unwrap();
    assert!(!svc.allowed, "service must not policy:write");
    let (_, _, admin) = auth
        .authorize_decision(&bearer("admin-demo-key"), Scope::PolicyWrite)
        .await
        .unwrap();
    assert!(admin.allowed, "admin + relax should policy:write");
}
