//! Identity HTTP — whoami + admin principal / API-key provisioning.

use super::AppState;
use crate::auth_audit::audit_decision;
use crate::models::auth_failure;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use coop_domain::{Principal, PrincipalStatus, Role, Scope};
use serde::Deserialize;

pub async fn whoami(State(s): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let (principal, proof) = match s.auth.authenticate(&headers).await {
        Ok(p) => p,
        Err(e) => {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    let assurance = principal.assurance(proof);
    Json(serde_json::json!({
        "agent_id": principal.agent_id,
        "tenant_id": principal.tenant_id,
        "roles": principal.roles,
        "fleet_ids": principal.fleet_ids,
        "identity_revision": principal.identity_revision,
        "assurance": assurance.as_str(),
        // Deprecated alias for assurance (PLAN_AUTH_TRUST).
        "trust": assurance.as_str(),
        "proof": proof,
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
pub struct CreatePrincipalBody {
    pub agent_id: String,
    pub tenant_id: String,
    pub roles: Vec<Role>,
    #[serde(default)]
    pub fleet_ids: Vec<String>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PatchPrincipalBody {
    pub tenant_id: Option<String>,
    pub roles: Option<Vec<Role>>,
    pub fleet_ids: Option<Vec<String>>,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MintApiKeyBody {
    #[serde(default = "default_label")]
    pub label: String,
}

fn default_label() -> String {
    "default".into()
}

fn require_store(
    s: &AppState,
) -> Result<&std::sync::Arc<coop_store::CoopStore>, (StatusCode, String)> {
    s.store.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "redis required for identity provisioning".into(),
        )
    })
}

async fn authorize_mutate(
    s: &AppState,
    headers: &HeaderMap,
) -> Result<(Principal, coop_domain::AuthorizationDecision), (StatusCode, String)> {
    let (principal, _evidence, decision) = s
        .auth
        .authorize_decision(headers, Scope::PolicyWrite)
        .await
        .map_err(|e| {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            (status, msg)
        })?;
    audit_decision("identity.mutate", &decision);
    if !decision.allowed {
        return Err((
            StatusCode::FORBIDDEN,
            decision
                .reason
                .map(|r| r.as_str().to_string())
                .unwrap_or_else(|| "denied".into()),
        ));
    }
    Ok((principal, decision))
}

async fn authorize_read(
    s: &AppState,
    headers: &HeaderMap,
) -> Result<Principal, (StatusCode, String)> {
    let (principal, _evidence, decision) = s
        .auth
        .authorize_decision(headers, Scope::AuditRead)
        .await
        .map_err(|e| {
            let msg = e.to_string();
            let (status, _) = auth_failure(&msg);
            (status, msg)
        })?;
    audit_decision("identity.read", &decision);
    if !decision.allowed {
        return Err((
            StatusCode::FORBIDDEN,
            decision
                .reason
                .map(|r| r.as_str().to_string())
                .unwrap_or_else(|| "denied".into()),
        ));
    }
    Ok(principal)
}

fn principal_json(p: &Principal) -> serde_json::Value {
    serde_json::json!({
        "agent_id": p.agent_id,
        "tenant_id": p.tenant_id,
        "roles": p.roles,
        "fleet_ids": p.fleet_ids,
        "status": p.status.as_str(),
        "identity_revision": p.identity_revision,
    })
}

fn status_str(raw: Option<&str>, fallback: PrincipalStatus) -> &'static str {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("disabled") => "disabled",
        Some("active") | None => {
            if matches!(fallback, PrincipalStatus::Disabled) {
                "disabled"
            } else {
                "active"
            }
        }
        Some(_) => "active",
    }
}

pub async fn create_principal(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreatePrincipalBody>,
) -> impl IntoResponse {
    if let Err((status, msg)) = authorize_mutate(&s, &headers).await {
        return (status, Json(serde_json::json!({ "error": msg }))).into_response();
    }
    let store = match require_store(&s) {
        Ok(st) => st,
        Err((status, msg)) => {
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    let agent_id = body.agent_id.trim().to_string();
    if agent_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "agent_id required" })),
        )
            .into_response();
    }
    let principal = Principal {
        agent_id: agent_id.clone(),
        tenant_id: body.tenant_id,
        roles: body.roles,
        fleet_ids: body.fleet_ids,
        status: if status_str(body.status.as_deref(), PrincipalStatus::Active) == "disabled" {
            PrincipalStatus::Disabled
        } else {
            PrincipalStatus::Active
        },
        identity_revision: 0,
    };
    let status = status_str(body.status.as_deref(), PrincipalStatus::Active);
    match store.auth().create_principal(&principal, status).await {
        Ok(p) => {
            tracing::info!(
                event = "identity.principal.create",
                agent_id = %p.agent_id,
                identity_revision = p.identity_revision,
                "identity.mutation"
            );
            (StatusCode::CREATED, Json(principal_json(&p))).into_response()
        }
        Err(e) => {
            let msg = e.to_string();
            let status = if msg.contains("principal_exists") {
                StatusCode::CONFLICT
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, Json(serde_json::json!({ "error": msg }))).into_response()
        }
    }
}

pub async fn get_principal(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let Err((status, msg)) = authorize_read(&s, &headers).await {
        return (status, Json(serde_json::json!({ "error": msg }))).into_response();
    }
    let store = match require_store(&s) {
        Ok(st) => st,
        Err((status, msg)) => {
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    match store.auth().get_principal(&id).await {
        Ok(Some(p)) => {
            let mut body = principal_json(&p);
            if let Ok(refs) = store.auth().list_credential_refs(&id).await {
                body["credential_refs"] = serde_json::json!(refs);
            }
            Json(body).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "principal_not_found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn patch_principal(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<PatchPrincipalBody>,
) -> impl IntoResponse {
    if let Err((status, msg)) = authorize_mutate(&s, &headers).await {
        return (status, Json(serde_json::json!({ "error": msg }))).into_response();
    }
    let store = match require_store(&s) {
        Ok(st) => st,
        Err((status, msg)) => {
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    let existing = match store.auth().get_principal(&id).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "principal_not_found" })),
            )
                .into_response();
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };
    let status = status_str(body.status.as_deref(), existing.status);
    let principal = Principal {
        agent_id: existing.agent_id.clone(),
        tenant_id: body.tenant_id.unwrap_or(existing.tenant_id),
        roles: body.roles.unwrap_or(existing.roles),
        fleet_ids: body.fleet_ids.unwrap_or(existing.fleet_ids),
        status: if status == "disabled" {
            PrincipalStatus::Disabled
        } else {
            PrincipalStatus::Active
        },
        identity_revision: existing.identity_revision,
    };
    match store.auth().update_principal(&principal, status).await {
        Ok(p) => {
            tracing::info!(
                event = "identity.principal.patch",
                agent_id = %p.agent_id,
                identity_revision = p.identity_revision,
                "identity.mutation"
            );
            Json(principal_json(&p)).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn mint_api_credential(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<MintApiKeyBody>,
) -> impl IntoResponse {
    if let Err((status, msg)) = authorize_mutate(&s, &headers).await {
        return (status, Json(serde_json::json!({ "error": msg }))).into_response();
    }
    let store = match require_store(&s) {
        Ok(st) => st,
        Err((status, msg)) => {
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    match store.auth().mint_api_credential(&id, &body.label).await {
        Ok(minted) => {
            tracing::info!(
                event = "identity.credential.mint",
                agent_id = %id,
                cred_ref = %minted.cred_ref,
                identity_revision = minted.identity_revision,
                "identity.mutation"
            );
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "agent_id": id,
                    "api_key": minted.plaintext,
                    "hash": minted.hash,
                    "cred_ref": minted.cred_ref,
                    "label": body.label,
                    "identity_revision": minted.identity_revision,
                })),
            )
                .into_response()
        }
        Err(e) => {
            let msg = e.to_string();
            let status = if msg.contains("principal_not_found") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, Json(serde_json::json!({ "error": msg }))).into_response()
        }
    }
}

pub async fn revoke_api_credential(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(hash): Path<String>,
) -> impl IntoResponse {
    if let Err((status, msg)) = authorize_mutate(&s, &headers).await {
        return (status, Json(serde_json::json!({ "error": msg }))).into_response();
    }
    let store = match require_store(&s) {
        Ok(st) => st,
        Err((status, msg)) => {
            return (status, Json(serde_json::json!({ "error": msg }))).into_response();
        }
    };
    match store.auth().revoke_api_credential(&hash).await {
        Ok(agent_id) => {
            tracing::info!(
                event = "identity.credential.revoke",
                agent_id = %agent_id,
                hash = %hash,
                "identity.mutation"
            );
            Json(serde_json::json!({
                "revoked": true,
                "agent_id": agent_id,
                "hash": hash,
            }))
            .into_response()
        }
        Err(e) => {
            let msg = e.to_string();
            let status = if msg.contains("credential_not_found") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, Json(serde_json::json!({ "error": msg }))).into_response()
        }
    }
}
