//! PrePilotAnalysis — ask → collect → synthesize → review → child TenantOnboarding.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::{
    ChildWorkflowOptions, SyncWorkflowContext, WorkflowContext, WorkflowContextView, WorkflowResult,
};

use crate::activities::CoopActivities;
use crate::domain::{
    Fleet, GateCommand, GateDecisionKind, InvokeSkillArgs, PipelineStatus, GATE_TIMEOUT,
};
use crate::onboard::{TenantOnboarding, TenantOnboardingInput, TenantOnboardingResult};
use crate::workflows::activity_opts;

pub const COLLECT_REPORT: &str = "prepilot.collect_report";
pub const COLLECT_INTERVIEW: &str = "prepilot.collect_interview";
pub const REVIEW_CONCLUSION: &str = "prepilot.review_conclusion";
pub const COLLECT_TIMEOUT: Duration = Duration::from_secs(14 * 24 * 60 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrePilotAnalysisInput {
    pub fleet_id: String,
    pub run_key: String,
    pub company: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(default = "default_seed_tier")]
    pub seed_tier: String,
    #[serde(default)]
    pub question_sets: Vec<String>,
    #[serde(default)]
    pub answer_pack: Value,
}

fn default_seed_tier() -> String {
    "standard".into()
}

impl PrePilotAnalysisInput {
    pub fn workflow_id(&self) -> String {
        format!("proc:{}:prepilot:{}", self.fleet_id, self.run_key)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnswerBatch {
    pub gate_id: String,
    pub actor: String,
    #[serde(default)]
    pub answers: Value,
}

impl AnswerBatch {
    pub fn normalize(mut self) -> Self {
        self.gate_id = match self.gate_id.as_str() {
            "collect_report" | "prepilot.collect_report" => COLLECT_REPORT.into(),
            "collect_interview" | "prepilot.collect_interview" => COLLECT_INTERVIEW.into(),
            other => other.into(),
        };
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrePilotAnalysisResult {
    pub workflow_id: String,
    pub fleet_id: String,
    pub run_key: String,
    pub status: PipelineStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<Value>,
    #[serde(default)]
    pub answer_pack: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboard: Option<TenantOnboardingResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<GateCommand>,
}

#[workflow]
pub struct PrePilotAnalysis {
    input: PrePilotAnalysisInput,
    fleet: Option<Fleet>,
    pending_gate: Option<String>,
    gate: Option<GateCommand>,
    answers: Option<AnswerBatch>,
    answer_pack: Value,
}

#[workflow_methods]
impl PrePilotAnalysis {
    #[init]
    fn new(_ctx: &WorkflowContextView, input: PrePilotAnalysisInput) -> Self {
        let answer_pack = if input.answer_pack.is_null() {
            Value::Object(Map::new())
        } else {
            input.answer_pack.clone()
        };
        Self {
            input,
            fleet: None,
            pending_gate: None,
            gate: None,
            answers: None,
            answer_pack,
        }
    }

    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>) -> WorkflowResult<PrePilotAnalysisResult> {
        let input = ctx.state(|s| s.input.clone());
        let opts = activity_opts();

        let fleet = ctx
            .execute_activity(
                CoopActivities::load_fleet,
                input.fleet_id.clone(),
                opts.clone(),
            )
            .await?;
        ctx.state_mut(|s| s.fleet = Some(fleet.clone()));

        // Ask report
        let _ = ctx
            .execute_activity(
                CoopActivities::invoke_skill,
                InvokeSkillArgs {
                    skill: "prepilot.ask".into(),
                    target_agent: "agents-http".into(),
                    data: json!({
                        "company": input.company,
                        "questionSet": "report",
                        "runKey": input.run_key,
                    }),
                },
                opts.clone(),
            )
            .await?;

        if let Some(timed_out) =
            wait_answers(ctx, &fleet, COLLECT_REPORT, COLLECT_TIMEOUT).await?
        {
            return Ok(timed_out);
        }

        // Ask interview
        let _ = ctx
            .execute_activity(
                CoopActivities::invoke_skill,
                InvokeSkillArgs {
                    skill: "prepilot.ask".into(),
                    target_agent: "agents-http".into(),
                    data: json!({
                        "company": input.company,
                        "questionSet": "interview",
                        "runKey": input.run_key,
                    }),
                },
                opts.clone(),
            )
            .await?;

        if let Some(timed_out) =
            wait_answers(ctx, &fleet, COLLECT_INTERVIEW, COLLECT_TIMEOUT).await?
        {
            return Ok(timed_out);
        }

        let answer_pack = ctx.state(|s| s.answer_pack.clone());
        let conclusion = ctx
            .execute_activity(
                CoopActivities::invoke_skill,
                InvokeSkillArgs {
                    skill: "prepilot.synthesize".into(),
                    target_agent: "agents-http".into(),
                    data: json!({
                        "company": input.company,
                        "runKey": input.run_key,
                        "answerPack": answer_pack,
                    }),
                },
                opts,
            )
            .await?;

        // Review conclusion gate
        ctx.state_mut(|s| {
            s.pending_gate = Some(REVIEW_CONCLUSION.into());
            s.gate = None;
        });
        loop {
            let timed_out = temporalio_sdk::workflows::select! {
                _ = ctx.timer(GATE_TIMEOUT) => true,
                _ = ctx.wait_condition(|s| s.gate.is_some()) => false,
            };
            if timed_out {
                ctx.state_mut(|s| s.pending_gate = None);
                return Ok(PrePilotAnalysisResult {
                    workflow_id: input.workflow_id(),
                    fleet_id: input.fleet_id,
                    run_key: input.run_key,
                    status: PipelineStatus::TimedOut,
                    conclusion: Some(conclusion),
                    answer_pack: ctx.state(|s| s.answer_pack.clone()),
                    onboard: None,
                    gate: None,
                });
            }
            let Some(gate) = ctx.state_mut(|s| s.gate.take()) else {
                continue;
            };
            let gate = gate.normalize();
            if !fleet.allows_member(&gate.actor) {
                continue;
            }
            match gate.decision {
                GateDecisionKind::Approve => {
                    ctx.state_mut(|s| s.pending_gate = None);
                    let answer_pack = ctx.state(|s| s.answer_pack.clone());
                    let child_input = TenantOnboardingInput {
                        fleet_id: input.fleet_id.clone(),
                        run_key: format!("onboard:{}", input.run_key),
                        company: input.company.clone(),
                        tenant_id: input.tenant_id.clone(),
                        seed_tier: input.seed_tier.clone(),
                        answer_pack: answer_pack.clone(),
                    };
                    let child_id = child_input.workflow_id();
                    let started = ctx
                        .start_child_workflow(
                            TenantOnboarding::run,
                            child_input,
                            ChildWorkflowOptions::workflow_id(child_id),
                        )
                        .await?;
                    let onboard = started.result().await?;
                    return Ok(PrePilotAnalysisResult {
                        workflow_id: input.workflow_id(),
                        fleet_id: input.fleet_id,
                        run_key: input.run_key,
                        status: match onboard.status {
                            PipelineStatus::Completed => PipelineStatus::Completed,
                            PipelineStatus::Rejected => PipelineStatus::Rejected,
                            PipelineStatus::TimedOut => PipelineStatus::TimedOut,
                        },
                        conclusion: Some(conclusion),
                        answer_pack,
                        onboard: Some(onboard),
                        gate: Some(gate),
                    });
                }
                GateDecisionKind::Reject => {
                    ctx.state_mut(|s| s.pending_gate = None);
                    return Ok(PrePilotAnalysisResult {
                        workflow_id: input.workflow_id(),
                        fleet_id: input.fleet_id,
                        run_key: input.run_key,
                        status: PipelineStatus::Rejected,
                        conclusion: Some(conclusion),
                        answer_pack: ctx.state(|s| s.answer_pack.clone()),
                        onboard: None,
                        gate: Some(gate),
                    });
                }
                GateDecisionKind::Changes => {
                    // Stay on review gate for a later approve/reject.
                    continue;
                }
            }
        }
    }

    #[signal(name = "AnswerBatch")]
    pub fn answer_batch(&mut self, _ctx: &mut SyncWorkflowContext<Self>, batch: AnswerBatch) {
        let batch = batch.normalize();
        if self.pending_gate.as_deref() == Some(batch.gate_id.as_str()) {
            self.answers = Some(batch);
        }
    }

    #[signal(name = "GateDecision")]
    pub fn gate_decision(&mut self, _ctx: &mut SyncWorkflowContext<Self>, cmd: GateCommand) {
        let cmd = cmd.normalize();
        if self.pending_gate.as_deref() == Some(cmd.gate_id.as_str()) {
            self.gate = Some(cmd);
        }
    }
}

async fn wait_answers(
    ctx: &mut WorkflowContext<PrePilotAnalysis>,
    fleet: &Fleet,
    gate_id: &str,
    timeout: Duration,
) -> WorkflowResult<Option<PrePilotAnalysisResult>> {
    let input = ctx.state(|s| s.input.clone());
    ctx.state_mut(|s| {
        s.pending_gate = Some(gate_id.into());
        s.answers = None;
    });
    loop {
        let timed_out = temporalio_sdk::workflows::select! {
            _ = ctx.timer(timeout) => true,
            _ = ctx.wait_condition(|s| s.answers.is_some()) => false,
        };
        if timed_out {
            ctx.state_mut(|s| s.pending_gate = None);
            return Ok(Some(PrePilotAnalysisResult {
                workflow_id: input.workflow_id(),
                fleet_id: input.fleet_id,
                run_key: input.run_key,
                status: PipelineStatus::TimedOut,
                conclusion: None,
                answer_pack: ctx.state(|s| s.answer_pack.clone()),
                onboard: None,
                gate: None,
            }));
        }
        let Some(batch) = ctx.state_mut(|s| s.answers.take()) else {
            continue;
        };
        if !fleet.allows_member(&batch.actor) {
            continue;
        }
        ctx.state_mut(|s| {
            merge_answers(&mut s.answer_pack, &batch.answers);
            s.pending_gate = None;
        });
        return Ok(None);
    }
}

fn merge_answers(pack: &mut Value, incoming: &Value) {
    if !pack.is_object() {
        *pack = Value::Object(Map::new());
    }
    let Some(dst) = pack.as_object_mut() else {
        return;
    };
    match incoming {
        Value::Object(src) => {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        other if !other.is_null() => {
            dst.insert("batch".into(), other.clone());
        }
        _ => {}
    }
}
