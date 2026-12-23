//! Fleet Temporal control — start / signal / status (PLAN_ONBOARDING T5 MVP).

use crate::auth_audit::audit_decision;
use crate::http::AppState;
use crate::hub::HubService;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use coop_temporal::{
    connect, AnswerBatch, ContractPipeline, ContractPipelineInput, DraftPackage, GateCommand,
    GateDecisionKind, PrePilotAnalysis, PrePilotAnalysisInput, TenantOnboarding,
    TenantOnboardingInput, TASK_QUEUE,
};
use serde::Deserialize;
use serde_json::{json, Value};
use temporalio_client::{WorkflowDescribeOptions, WorkflowSignalOptions, WorkflowStartOptions};

#[derive(Clone)]
pub struct TemporalConfig {
    pub temporal_address: String,
    pub temporal_namespace: String,
    pub task_queue: String,
}

impl TemporalConfig {
    pub fn from_env() -> Self {
        Self {
            temporal_address: std::env::var("TEMPORAL_ADDRESS")
                .unwrap_or_else(|_| "localhost:7233".into()),
            temporal_namespace: std::env::var("TEMPORAL_NAMESPACE")
                .unwrap_or_else(|_| "default".into()),
            task_queue: std::env::var("TEMPORAL_TASK_QUEUE").unwrap_or_else(|_| TASK_QUEUE.into()),
        }
    }

    /// Process BC readiness: open a Temporal frontend connection.
    pub async fn ping(&self) -> anyhow::Result<()> {
        let _ = connect().await?;
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct FleetStartBody {
    /// `PrePilotAnalysis` | `TenantOnboarding` | `ContractPipeline`
    pub workflow: String,
    #[serde(default)]
    pub run_key: Option<String>,
    pub company: String,
    #[serde(default)]
    pub tenant_id: Option<String>,
    #[serde(default)]
    pub seed_tier: Option<String>,
    #[serde(default)]
    pub answer_pack: Option<Value>,
    /// Opaque Lindle question-set names (optional; otherwise `prepilot.plan` supplies phases).
    #[serde(default)]
    pub question_sets: Option<Vec<String>>,
    /// Skip collect/review gates and complete onboard after provision.
    #[serde(default)]
    pub auto_approve: Option<bool>,
    #[serde(default)]
    pub data: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct FleetSignalBody {
    /// `GateDecision` | `AnswerBatch`
    pub signal: String,
    #[serde(default)]
    pub gate_id: Option<String>,
    #[serde(default = "default_actor")]
    pub actor: String,
    #[serde(default = "default_approve")]
    pub decision: String,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub answers: Option<Value>,
    /// Which workflow type owns the signal handler (defaults from workflow id prefix).
    #[serde(default)]
    pub workflow: Option<String>,
}

fn default_actor() -> String {
    "operator".into()
}
fn default_approve() -> String {
    "approve".into()
}

fn run_key_or_now(prefix: &str, run_key: Option<String>) -> String {
    run_key.unwrap_or_else(|| {
        format!(
            "{prefix}:{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        )
    })
}

fn parse_decision(raw: &str) -> anyhow::Result<GateDecisionKind> {
    match raw.to_ascii_lowercase().as_str() {
        "approve" => Ok(GateDecisionKind::Approve),
        "reject" => Ok(GateDecisionKind::Reject),
        "changes" => Ok(GateDecisionKind::Changes),
        other => anyhow::bail!("decision must be approve|reject|changes, got {other}"),
    }
}

#[derive(Clone, Copy)]
enum WorkflowKind {
    PrePilotAnalysis,
    TenantOnboarding,
    ContractPipeline,
}

impl WorkflowKind {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "prepilotanalysis" | "prepilot" | "prepilot.analysis" => Some(Self::PrePilotAnalysis),
            "tenantonboarding" | "onboard" | "onboarding" => Some(Self::TenantOnboarding),
            "contractpipeline" | "contract" => Some(Self::ContractPipeline),
            _ => None,
        }
    }

    fn from_workflow_id(workflow_id: &str, explicit: Option<&str>) -> anyhow::Result<Self> {
        if let Some(w) = explicit {
            return Self::parse(w).ok_or_else(|| anyhow::anyhow!("unknown workflow `{w}`"));
        }
        // Onboard run keys can embed "prepilot:…" — check onboard first.
        Ok(if workflow_id.contains(":onboard:") {
            Self::TenantOnboarding
        } else if workflow_id.contains(":prepilot:") {
            Self::PrePilotAnalysis
        } else {
            Self::ContractPipeline
        })
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::PrePilotAnalysis => "PrePilotAnalysis",
            Self::TenantOnboarding => "TenantOnboarding",
            Self::ContractPipeline => "ContractPipeline",
        }
    }

    fn default_gate_id(self) -> &'static str {
        match self {
            Self::PrePilotAnalysis => "prepilot.review",
            Self::TenantOnboarding => "onboard.review_tenant",
            Self::ContractPipeline => "human.review_drafts",
        }
    }
}

pub async fn fleet_start(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(fleet_id): Path<String>,
    Json(body): Json<FleetStartBody>,
) -> impl IntoResponse {
    let (principal, decision) =
        match require_fleet_op(&s, &headers, &fleet_id, coop_domain::Scope::FleetRunStart).await {
            Ok(v) => v,
            Err(resp) => return *resp,
        };
    let client = match connect().await {
        Ok(c) => c,
        Err(e) => {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("temporal connect: {e}") })),
            )
                .into_response();
        }
    };

    let Some(kind) = WorkflowKind::parse(&body.workflow) else {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({
                "error": format!("unknown workflow `{}`", body.workflow),
                "allowed": ["PrePilotAnalysis", "TenantOnboarding", "ContractPipeline"],
            })),
        )
            .into_response();
    };
    let security = run_security_metadata(&principal, &fleet_id, decision.fleet_revision);
    let result = match kind {
        WorkflowKind::PrePilotAnalysis => {
            let run_key = run_key_or_now("prepilot", body.run_key);
            let input = PrePilotAnalysisInput {
                fleet_id: fleet_id.clone(),
                run_key: run_key.clone(),
                company: body.company.clone(),
                tenant_id: body.tenant_id.clone(),
                seed_tier: body.seed_tier.unwrap_or_else(|| "standard".into()),
                // Sets come from Lindle (request body or prepilot.plan) — Coop stays opaque.
                question_sets: body.question_sets.clone().unwrap_or_default(),
                answer_pack: body.answer_pack.unwrap_or(Value::Null),
                auto_approve: body.auto_approve.unwrap_or(false),
                coop_security: Some(security.clone()),
            };
            let workflow_id = input.workflow_id();
            client
                .start_workflow(
                    PrePilotAnalysis::run,
                    input,
                    WorkflowStartOptions::new(&s.temporal.task_queue, &workflow_id).build(),
                )
                .await
                .map(|_| workflow_id)
        }
        WorkflowKind::TenantOnboarding => {
            let run_key = run_key_or_now("onboard", body.run_key);
            let input = TenantOnboardingInput {
                fleet_id: fleet_id.clone(),
                run_key: run_key.clone(),
                company: body.company.clone(),
                tenant_id: body.tenant_id.clone(),
                seed_tier: body.seed_tier.unwrap_or_else(|| "lite".into()),
                answer_pack: body.answer_pack.unwrap_or_else(|| json!({})),
                auto_approve: body.auto_approve.unwrap_or(false),
                coop_security: Some(security.clone()),
            };
            let workflow_id = input.workflow_id();
            client
                .start_workflow(
                    TenantOnboarding::run,
                    input,
                    WorkflowStartOptions::new(&s.temporal.task_queue, &workflow_id).build(),
                )
                .await
                .map(|_| workflow_id)
        }
        WorkflowKind::ContractPipeline => {
            let run_key = run_key_or_now("ctr", body.run_key);
            let input = ContractPipelineInput {
                fleet_id: fleet_id.clone(),
                run_key: run_key.clone(),
                company: body.company.clone(),
                contract_id: Some(run_key.clone()),
                tenant_id: body.tenant_id.clone(),
                package: DraftPackage::for_company(&body.company),
                data: body.data.unwrap_or(json!({})),
                coop_security: Some(security.clone()),
            };
            let workflow_id = input.workflow_id();
            client
                .start_workflow(
                    ContractPipeline::run,
                    input,
                    WorkflowStartOptions::new(&s.temporal.task_queue, &workflow_id).build(),
                )
                .await
                .map(|_| workflow_id)
        }
    };

    match result {
        Ok(workflow_id) => {
            persist_run_start(
                &s.hub,
                &workflow_id,
                &fleet_id,
                &principal.agent_id,
                decision.fleet_revision,
            );
            Json(json!({
                "ok": true,
                "fleetId": fleet_id,
                "workflowId": workflow_id,
                "workflow": body.workflow,
                "skills": ["fleet.start", "fleet.signal", "fleet.status"],
                "security": security,
            }))
            .into_response()
        }
        Err(e) => (
            axum::http::StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("start failed: {e}") })),
        )
            .into_response(),
    }
}

fn persist_run_start(
    hub: &HubService,
    workflow_id: &str,
    fleet_id: &str,
    principal_id: &str,
    fleet_revision: Option<u64>,
) {
    let Some(store) = hub.store().cloned() else {
        return;
    };
    let updated_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let run = coop_store::StoredRun {
        workflow_id: workflow_id.to_string(),
        fleet_id: fleet_id.to_string(),
        status: "running".into(),
        initiated_by_principal: Some(principal_id.to_string()),
        initiated_by_agent: Some(principal_id.to_string()),
        authorization_revision: fleet_revision,
        updated_at,
    };
    tokio::spawn(async move {
        if let Err(e) = store.runs().put(&run).await {
            tracing::debug!(error = %e, "run persist skipped");
        }
    });
}

pub async fn fleet_signal(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((fleet_id, workflow_id)): Path<(String, String)>,
    Json(body): Json<FleetSignalBody>,
) -> impl IntoResponse {
    let (principal, _decision) =
        match require_fleet_op(&s, &headers, &fleet_id, coop_domain::Scope::FleetRunSignal).await {
            Ok(v) => v,
            Err(resp) => return *resp,
        };
    if let Err(msg) = ensure_workflow_in_fleet(&workflow_id, &fleet_id) {
        return crate::http::json_error(axum::http::StatusCode::FORBIDDEN, msg);
    }
    let actor = match bind_signal_actor(&principal, &fleet_id, &body.actor) {
        Ok(a) => a,
        Err(msg) => return crate::http::json_error(axum::http::StatusCode::FORBIDDEN, msg),
    };
    let mut body = body;
    body.actor = actor;
    let client = match connect().await {
        Ok(c) => c,
        Err(e) => {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("temporal connect: {e}") })),
            )
                .into_response();
        }
    };

    let signal = body.signal.to_ascii_lowercase();

    let outcome = async {
        let kind = WorkflowKind::from_workflow_id(&workflow_id, body.workflow.as_deref())?;
        match (kind, signal.as_str()) {
            (WorkflowKind::PrePilotAnalysis, "answerbatch" | "answer_batch" | "answers") => {
                let gate_id = body
                    .gate_id
                    .clone()
                    .unwrap_or_else(|| "prepilot.collect.report".into());
                let payload = AnswerBatch {
                    gate_id,
                    actor: body.actor.clone(),
                    answers: body.answers.clone().unwrap_or(json!({})),
                };
                client
                    .get_workflow_handle::<PrePilotAnalysis>(&workflow_id)
                    .signal(
                        PrePilotAnalysis::answer_batch,
                        payload.clone(),
                        WorkflowSignalOptions::default(),
                    )
                    .await?;
                Ok::<_, anyhow::Error>(
                    json!({ "signaled": true, "signal": "AnswerBatch", "payload": payload }),
                )
            }
            (kind, "gatedecision" | "gate_decision" | "gate") => {
                let decision = parse_decision(&body.decision)?;
                let payload = GateCommand {
                    gate_id: body
                        .gate_id
                        .clone()
                        .unwrap_or_else(|| kind.default_gate_id().into()),
                    decision,
                    actor: body.actor.clone(),
                    comment: body.comment.clone(),
                };
                let opts = WorkflowSignalOptions::default();
                match kind {
                    WorkflowKind::PrePilotAnalysis => {
                        client
                            .get_workflow_handle::<PrePilotAnalysis>(&workflow_id)
                            .signal(PrePilotAnalysis::gate_decision, payload.clone(), opts)
                            .await?;
                    }
                    WorkflowKind::TenantOnboarding => {
                        client
                            .get_workflow_handle::<TenantOnboarding>(&workflow_id)
                            .signal(TenantOnboarding::gate_decision, payload.clone(), opts)
                            .await?;
                    }
                    WorkflowKind::ContractPipeline => {
                        client
                            .get_workflow_handle::<ContractPipeline>(&workflow_id)
                            .signal(ContractPipeline::gate_decision, payload.clone(), opts)
                            .await?;
                    }
                }
                Ok(json!({ "signaled": true, "signal": "GateDecision", "payload": payload }))
            }
            (w, sig) => anyhow::bail!("unsupported signal `{sig}` for workflow `{}`", w.as_str()),
        }
    }
    .await;

    match outcome {
        Ok(body) => Json(body).into_response(),
        Err(e) => crate::http::json_error(axum::http::StatusCode::BAD_GATEWAY, format!("{e}")),
    }
}

pub async fn fleet_status(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((fleet_id, workflow_id)): Path<(String, String)>,
) -> impl IntoResponse {
    if let Err(resp) =
        require_fleet_op(&s, &headers, &fleet_id, coop_domain::Scope::FleetRunRead).await
    {
        return *resp;
    }
    if let Err(msg) = ensure_workflow_in_fleet(&workflow_id, &fleet_id) {
        return crate::http::json_error(axum::http::StatusCode::FORBIDDEN, msg);
    }
    let client = match connect().await {
        Ok(c) => c,
        Err(e) => {
            return crate::http::json_error(
                axum::http::StatusCode::BAD_GATEWAY,
                format!("temporal connect: {e}"),
            );
        }
    };

    let kind = WorkflowKind::from_workflow_id(&workflow_id, None)
        .unwrap_or(WorkflowKind::ContractPipeline);
    let opts = WorkflowDescribeOptions::default();
    let described = match kind {
        WorkflowKind::PrePilotAnalysis => {
            client
                .get_workflow_handle::<PrePilotAnalysis>(&workflow_id)
                .describe(opts)
                .await
        }
        WorkflowKind::TenantOnboarding => {
            client
                .get_workflow_handle::<TenantOnboarding>(&workflow_id)
                .describe(opts)
                .await
        }
        WorkflowKind::ContractPipeline => {
            client
                .get_workflow_handle::<ContractPipeline>(&workflow_id)
                .describe(opts)
                .await
        }
    };

    match described {
        Ok(desc) => Json(json!({
            "workflowId": workflow_id,
            "workflow": kind.as_str(),
            "status": format!("{:?}", desc.status()),
            "runId": desc.run_id(),
        }))
        .into_response(),
        Err(e) => crate::http::json_error(axum::http::StatusCode::BAD_GATEWAY, format!("{e}")),
    }
}

async fn require_fleet_op(
    s: &AppState,
    headers: &HeaderMap,
    fleet_id: &str,
    scope: coop_domain::Scope,
) -> Result<
    (coop_domain::Principal, coop_domain::AuthorizationDecision),
    Box<axum::response::Response>,
> {
    let (principal, evidence, _decision) =
        crate::http::scope_gate::authorize_scope(&s.auth, headers, scope, "fleet.run.scope")
            .await
            .map_err(Box::new)?;
    match s
        .hub
        .check_fleet_member(&principal, fleet_id, evidence.assurance)
        .await
    {
        Ok(decision) => {
            audit_decision("fleet.run", &decision);
            Ok((principal, decision))
        }
        Err(e) => Err(Box::new(crate::http::json_error(
            e.http_status(),
            e.to_string(),
        ))),
    }
}

/// Workflow ids are `proc:{fleet_id}:…` — path fleet must match binding.
fn ensure_workflow_in_fleet(workflow_id: &str, fleet_id: &str) -> Result<(), String> {
    let prefix = format!("proc:{fleet_id}:");
    if workflow_id.starts_with(&prefix) {
        Ok(())
    } else {
        Err(format!(
            "workflow_fleet_mismatch: `{workflow_id}` is not bound to fleet `{fleet_id}`"
        ))
    }
}

/// Signal actor must equal caller agent_id, unless Service/Admin with grant for **this** fleet.
fn bind_signal_actor(
    principal: &coop_domain::Principal,
    fleet_id: &str,
    body_actor: &str,
) -> Result<String, String> {
    if principal.has_fleet_scope(fleet_id) {
        return Ok(body_actor.to_string());
    }
    let caller = principal
        .mapped_agent_id()
        .ok_or_else(|| "identity_mapping_missing: signal requires agent mapping".to_string())?;
    if body_actor != caller {
        return Err(format!(
            "actor `{body_actor}` must equal caller `{caller}` (body agent_id is not authoritative)"
        ));
    }
    Ok(caller.to_string())
}

/// Attribution only — not a permanent AuthZ grant (PLAN_AUTH_TRUST §8).
fn run_security_metadata(
    principal: &coop_domain::Principal,
    fleet_id: &str,
    fleet_revision: Option<u64>,
) -> Value {
    json!({
        "fleet_id": fleet_id,
        "initiated_by_principal": principal.agent_id,
        "initiated_by_agent": principal.mapped_agent_id(),
        "authorization_revision": {
            "identity_revision": principal.identity_revision,
            "fleet_revision": fleet_revision,
        },
    })
}
