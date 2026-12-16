//! Fleet Temporal control — start / signal / status (PLAN_ONBOARDING T5 MVP).

use std::str::FromStr;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use coop_identity::IdentityAuth;
use coop_temporal::{
    AnswerBatch, ContractPipeline, ContractPipelineInput, DraftPackage, GateCommand,
    GateDecisionKind, PrePilotAnalysis, PrePilotAnalysisInput, TenantOnboarding,
    TenantOnboardingInput, TASK_QUEUE,
};
use serde::Deserialize;
use serde_json::{json, Value};
use temporalio_client::{
    Client, ClientOptions, Connection, ConnectionOptions, Url, WorkflowDescribeOptions,
    WorkflowSignalOptions, WorkflowStartOptions,
};

#[derive(Clone)]
pub struct TemporalFleetState {
    pub auth: std::sync::Arc<IdentityAuth>,
    pub temporal_address: String,
    pub temporal_namespace: String,
    pub task_queue: String,
}

impl TemporalFleetState {
    pub fn from_env(auth: std::sync::Arc<IdentityAuth>) -> Self {
        Self {
            auth,
            temporal_address: std::env::var("TEMPORAL_ADDRESS")
                .unwrap_or_else(|_| "localhost:7233".into()),
            temporal_namespace: std::env::var("TEMPORAL_NAMESPACE")
                .unwrap_or_else(|_| "default".into()),
            task_queue: std::env::var("TEMPORAL_TASK_QUEUE")
                .unwrap_or_else(|_| TASK_QUEUE.into()),
        }
    }

    async fn client(&self) -> anyhow::Result<Client> {
        let url = if self.temporal_address.starts_with("http") {
            self.temporal_address.clone()
        } else {
            format!("http://{}", self.temporal_address)
        };
        let connection =
            Connection::connect(ConnectionOptions::new(Url::from_str(&url)?).build()).await?;
        Ok(Client::new(
            connection,
            ClientOptions::new(self.temporal_namespace.clone()).build(),
        )?)
    }

    /// Process BC readiness: open a Temporal frontend connection.
    pub async fn ping(&self) -> anyhow::Result<()> {
        let _ = self.client().await?;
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
    "agent-a".into()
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

fn infer_workflow(workflow_id: &str, explicit: Option<&str>) -> String {
    if let Some(w) = explicit {
        return w.to_string();
    }
    // Onboard run keys can embed "prepilot:…" — check onboard first.
    if workflow_id.contains(":onboard:") {
        "TenantOnboarding".into()
    } else if workflow_id.contains(":prepilot:") {
        "PrePilotAnalysis".into()
    } else {
        "ContractPipeline".into()
    }
}

pub async fn fleet_start(
    State(s): State<TemporalFleetState>,
    headers: HeaderMap,
    Path(fleet_id): Path<String>,
    Json(body): Json<FleetStartBody>,
) -> impl IntoResponse {
    if let Err(resp) = require_auth(&s, &headers).await {
        return resp;
    }
    let client = match s.client().await {
        Ok(c) => c,
        Err(e) => {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("temporal connect: {e}") })),
            )
                .into_response();
        }
    };

    let wf = body.workflow.to_ascii_lowercase();
    let result = match wf.as_str() {
        "prepilotanalysis" | "prepilot" | "prepilot.analysis" => {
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
            };
            let workflow_id = input.workflow_id();
            client
                .start_workflow(
                    PrePilotAnalysis::run,
                    input,
                    WorkflowStartOptions::new(&s.task_queue, &workflow_id).build(),
                )
                .await
                .map(|_| workflow_id)
        }
        "tenantonboarding" | "onboard" | "onboarding" => {
            let run_key = run_key_or_now("onboard", body.run_key);
            let input = TenantOnboardingInput {
                fleet_id: fleet_id.clone(),
                run_key: run_key.clone(),
                company: body.company.clone(),
                tenant_id: body.tenant_id.clone(),
                seed_tier: body.seed_tier.unwrap_or_else(|| "lite".into()),
                answer_pack: body.answer_pack.unwrap_or_else(|| json!({})),
                auto_approve: body.auto_approve.unwrap_or(false),
            };
            let workflow_id = input.workflow_id();
            client
                .start_workflow(
                    TenantOnboarding::run,
                    input,
                    WorkflowStartOptions::new(&s.task_queue, &workflow_id).build(),
                )
                .await
                .map(|_| workflow_id)
        }
        "contractpipeline" | "contract" => {
            let run_key = run_key_or_now("ctr", body.run_key);
            let input = ContractPipelineInput {
                fleet_id: fleet_id.clone(),
                run_key: run_key.clone(),
                company: body.company.clone(),
                contract_id: Some(run_key.clone()),
                tenant_id: body.tenant_id.clone(),
                package: DraftPackage::for_company(&body.company),
                data: body.data.unwrap_or(json!({})),
            };
            let workflow_id = input.workflow_id();
            client
                .start_workflow(
                    ContractPipeline::run,
                    input,
                    WorkflowStartOptions::new(&s.task_queue, &workflow_id).build(),
                )
                .await
                .map(|_| workflow_id)
        }
        other => {
            return (
                axum::http::StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": format!("unknown workflow `{other}`"),
                    "allowed": ["PrePilotAnalysis", "TenantOnboarding", "ContractPipeline"],
                })),
            )
                .into_response();
        }
    };

    match result {
        Ok(workflow_id) => Json(json!({
            "ok": true,
            "fleetId": fleet_id,
            "workflowId": workflow_id,
            "workflow": body.workflow,
            "skills": ["fleet.start", "fleet.signal", "fleet.status"],
        }))
        .into_response(),
        Err(e) => (
            axum::http::StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("start failed: {e}") })),
        )
            .into_response(),
    }
}

pub async fn fleet_signal(
    State(s): State<TemporalFleetState>,
    headers: HeaderMap,
    Path((fleet_id, workflow_id)): Path<(String, String)>,
    Json(body): Json<FleetSignalBody>,
) -> impl IntoResponse {
    if let Err(resp) = require_auth(&s, &headers).await {
        return resp;
    }
    let _ = fleet_id;
    let client = match s.client().await {
        Ok(c) => c,
        Err(e) => {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("temporal connect: {e}") })),
            )
                .into_response();
        }
    };

    let kind = infer_workflow(&workflow_id, body.workflow.as_deref());
    let signal = body.signal.to_ascii_lowercase();

    let outcome = async {
        match (kind.as_str(), signal.as_str()) {
            ("PrePilotAnalysis", "answerbatch" | "answer_batch" | "answers") => {
                let gate_id = body
                    .gate_id
                    .clone()
                    .unwrap_or_else(|| "prepilot.collect.report".into());
                let payload = AnswerBatch {
                    gate_id,
                    actor: body.actor.clone(),
                    answers: body.answers.clone().unwrap_or(json!({})),
                };
                let handle = client.get_workflow_handle::<PrePilotAnalysis>(&workflow_id);
                handle
                    .signal(
                        PrePilotAnalysis::answer_batch,
                        payload.clone(),
                        WorkflowSignalOptions::default(),
                    )
                    .await?;
                Ok::<_, anyhow::Error>(json!({ "signaled": true, "signal": "AnswerBatch", "payload": payload }))
            }
            ("PrePilotAnalysis", "gatedecision" | "gate_decision" | "gate") => {
                let decision = parse_decision(&body.decision)?;
                let payload = GateCommand {
                    gate_id: body
                        .gate_id
                        .clone()
                        .unwrap_or_else(|| "prepilot.review".into()),
                    decision,
                    actor: body.actor.clone(),
                    comment: body.comment.clone(),
                };
                let handle = client.get_workflow_handle::<PrePilotAnalysis>(&workflow_id);
                handle
                    .signal(
                        PrePilotAnalysis::gate_decision,
                        payload.clone(),
                        WorkflowSignalOptions::default(),
                    )
                    .await?;
                Ok(json!({ "signaled": true, "signal": "GateDecision", "payload": payload }))
            }
            ("TenantOnboarding", "gatedecision" | "gate_decision" | "gate") => {
                let decision = parse_decision(&body.decision)?;
                let payload = GateCommand {
                    gate_id: body
                        .gate_id
                        .clone()
                        .unwrap_or_else(|| "onboard.review_tenant".into()),
                    decision,
                    actor: body.actor.clone(),
                    comment: body.comment.clone(),
                };
                let handle = client.get_workflow_handle::<TenantOnboarding>(&workflow_id);
                handle
                    .signal(
                        TenantOnboarding::gate_decision,
                        payload.clone(),
                        WorkflowSignalOptions::default(),
                    )
                    .await?;
                Ok(json!({ "signaled": true, "signal": "GateDecision", "payload": payload }))
            }
            ("ContractPipeline", "gatedecision" | "gate_decision" | "gate") => {
                let decision = parse_decision(&body.decision)?;
                let payload = GateCommand {
                    gate_id: body
                        .gate_id
                        .clone()
                        .unwrap_or_else(|| "human.review_drafts".into()),
                    decision,
                    actor: body.actor.clone(),
                    comment: body.comment.clone(),
                };
                let handle = client.get_workflow_handle::<ContractPipeline>(&workflow_id);
                handle
                    .signal(
                        ContractPipeline::gate_decision,
                        payload.clone(),
                        WorkflowSignalOptions::default(),
                    )
                    .await?;
                Ok(json!({ "signaled": true, "signal": "GateDecision", "payload": payload }))
            }
            (w, sig) => anyhow::bail!("unsupported signal `{sig}` for workflow `{w}`"),
        }
    }
    .await;

    match outcome {
        Ok(body) => Json(body).into_response(),
        Err(e) => (
            axum::http::StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("{e}") })),
        )
            .into_response(),
    }
}

pub async fn fleet_status(
    State(s): State<TemporalFleetState>,
    headers: HeaderMap,
    Path((fleet_id, workflow_id)): Path<(String, String)>,
) -> impl IntoResponse {
    if let Err(resp) = require_auth(&s, &headers).await {
        return resp;
    }
    let _ = fleet_id;
    let client = match s.client().await {
        Ok(c) => c,
        Err(e) => {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("temporal connect: {e}") })),
            )
                .into_response();
        }
    };

    let kind = infer_workflow(&workflow_id, None);
    let described = async {
        match kind.as_str() {
            "PrePilotAnalysis" => {
                let handle = client.get_workflow_handle::<PrePilotAnalysis>(&workflow_id);
                let desc = handle.describe(WorkflowDescribeOptions::default()).await?;
                Ok::<_, anyhow::Error>(json!({
                    "workflowId": workflow_id,
                    "workflow": kind,
                    "status": format!("{:?}", desc.status()),
                    "runId": desc.run_id(),
                }))
            }
            "TenantOnboarding" => {
                let handle = client.get_workflow_handle::<TenantOnboarding>(&workflow_id);
                let desc = handle.describe(WorkflowDescribeOptions::default()).await?;
                Ok(json!({
                    "workflowId": workflow_id,
                    "workflow": kind,
                    "status": format!("{:?}", desc.status()),
                    "runId": desc.run_id(),
                }))
            }
            _ => {
                let handle = client.get_workflow_handle::<ContractPipeline>(&workflow_id);
                let desc = handle.describe(WorkflowDescribeOptions::default()).await?;
                Ok(json!({
                    "workflowId": workflow_id,
                    "workflow": kind,
                    "status": format!("{:?}", desc.status()),
                    "runId": desc.run_id(),
                }))
            }
        }
    }
    .await;

    match described {
        Ok(body) => Json(body).into_response(),
        Err(e) => (
            axum::http::StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("{e}") })),
        )
            .into_response(),
    }
}

async fn require_auth(
    s: &TemporalFleetState,
    headers: &HeaderMap,
) -> Result<(), axum::response::Response> {
    match s.auth.authenticate(headers).await {
        Ok(_) => Ok(()),
        Err(e) => {
            let msg = e.to_string();
            Err((
                axum::http::StatusCode::UNAUTHORIZED,
                Json(json!({ "error": msg })),
            )
                .into_response())
        }
    }
}
