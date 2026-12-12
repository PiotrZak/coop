//! PrePilotAnalysis — Coop orchestration only.
//! Domain plan (sets, gates, skills, answer shape) comes from Lindle `prepilot.plan`.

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

/// Fallback only when Lindle `prepilot.plan` is unavailable.
const FALLBACK_REVIEW_GATE: &str = "prepilot.review";
const COLLECT_TIMEOUT: Duration = Duration::from_secs(14 * 24 * 60 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrePilotAnalysisInput {
    pub fleet_id: String,
    pub run_key: String,
    pub company: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(default = "default_seed_tier")]
    pub seed_tier: String,
    /// Opaque set names from Lindle (e.g. report / interview). Empty → ask Lindle plan.
    #[serde(default)]
    pub question_sets: Vec<String>,
    #[serde(default)]
    pub answer_pack: Value,
    /// Form / API path: skip collect + review gates and start TenantOnboarding.
    #[serde(default)]
    pub auto_approve: bool,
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
        // Accept Lindle canonical + legacy aliases without encoding domain sets here.
        self.gate_id = match self.gate_id.as_str() {
            "collect_report" | "prepilot.collect_report" => "prepilot.collect.report".into(),
            "collect_interview" | "prepilot.collect_interview" => {
                "prepilot.collect.interview".into()
            }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Value>,
}

#[derive(Debug, Clone)]
struct CollectPhase {
    set: String,
    gate_id: String,
    skill: String,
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

        // Domain plan from Lindle — Coop does not invent report/interview phases.
        let plan = ctx
            .execute_activity(
                CoopActivities::invoke_skill,
                InvokeSkillArgs {
                    skill: "prepilot.plan".into(),
                    target_agent: "agents-http".into(),
                    data: json!({
                        "company": input.company,
                        "runKey": input.run_key,
                        "questionSets": input.question_sets,
                    }),
                },
                opts.clone(),
            )
            .await
            .unwrap_or_else(|_| json!({}));

        let (phases, review_gate, synthesize_skill) =
            resolve_plan(&plan, &input.question_sets);
        // Form submits seed the pack up front — don't block on AnswerBatch races.
        let auto = input.auto_approve || pack_has_answers(&input.answer_pack);

        for phase in &phases {
            let _ = ctx
                .execute_activity(
                    CoopActivities::invoke_skill,
                    InvokeSkillArgs {
                        skill: phase.skill.clone(),
                        target_agent: "agents-http".into(),
                        data: json!({
                            "company": input.company,
                            "questionSet": phase.set,
                            "runKey": input.run_key,
                        }),
                    },
                    opts.clone(),
                )
                .await?;

            if pack_has_set(&ctx.state(|s| s.answer_pack.clone()), &phase.set) {
                continue;
            }

            if let Some(timed_out) =
                wait_answers(ctx, &fleet, &phase.gate_id, COLLECT_TIMEOUT).await?
            {
                return Ok(timed_out);
            }
        }

        let answer_pack = ctx.state(|s| s.answer_pack.clone());
        let conclusion = ctx
            .execute_activity(
                CoopActivities::invoke_skill,
                InvokeSkillArgs {
                    skill: synthesize_skill,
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

        if auto {
            return start_onboard_child(ctx, &input, conclusion, plan, None).await;
        }

        ctx.state_mut(|s| {
            s.pending_gate = Some(review_gate.clone());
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
                    plan: Some(plan),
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
                    return start_onboard_child(ctx, &input, conclusion, plan, Some(gate)).await;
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
                        plan: Some(plan),
                    });
                }
                GateDecisionKind::Changes => {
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

fn pack_has_answers(pack: &Value) -> bool {
    match pack {
        Value::Object(map) => map.iter().any(|(k, v)| {
            if k.starts_with('_') {
                return false;
            }
            match v {
                Value::Object(section) => !section.is_empty(),
                Value::String(s) => !s.trim().is_empty(),
                Value::Null => false,
                _ => true,
            }
        }),
        _ => false,
    }
}

fn pack_has_set(pack: &Value, set: &str) -> bool {
    pack.get(set)
        .and_then(|v| v.as_object())
        .map(|o| !o.is_empty())
        .unwrap_or(false)
}

async fn start_onboard_child(
    ctx: &mut WorkflowContext<PrePilotAnalysis>,
    input: &PrePilotAnalysisInput,
    conclusion: Value,
    plan: Value,
    gate: Option<GateCommand>,
) -> WorkflowResult<PrePilotAnalysisResult> {
    let answer_pack = ctx.state(|s| s.answer_pack.clone());
    let child_input = TenantOnboardingInput {
        fleet_id: input.fleet_id.clone(),
        run_key: format!("onboard:{}", input.run_key),
        company: input.company.clone(),
        tenant_id: input.tenant_id.clone(),
        seed_tier: input.seed_tier.clone(),
        answer_pack: answer_pack.clone(),
        auto_approve: input.auto_approve || pack_has_answers(&answer_pack),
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
    Ok(PrePilotAnalysisResult {
        workflow_id: input.workflow_id(),
        fleet_id: input.fleet_id.clone(),
        run_key: input.run_key.clone(),
        status: match onboard.status {
            PipelineStatus::Completed => PipelineStatus::Completed,
            PipelineStatus::Rejected => PipelineStatus::Rejected,
            PipelineStatus::TimedOut => PipelineStatus::TimedOut,
        },
        conclusion: Some(conclusion),
        answer_pack,
        onboard: Some(onboard),
        gate,
        plan: Some(plan),
    })
}

fn resolve_plan(plan: &Value, question_sets: &[String]) -> (Vec<CollectPhase>, String, String) {
    let mut phases = Vec::new();
    if let Some(arr) = plan.get("phases").and_then(|v| v.as_array()) {
        for item in arr {
            let set = item
                .get("set")
                .or_else(|| item.get("questionSet"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if set.is_empty() {
                continue;
            }
            let gate_id = item
                .get("gateId")
                .or_else(|| item.get("gate_id"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("prepilot.collect.{set}"));
            let skill = item
                .get("skill")
                .and_then(|v| v.as_str())
                .unwrap_or("prepilot.ask")
                .to_string();
            phases.push(CollectPhase {
                set,
                gate_id,
                skill,
            });
        }
    }

    if phases.is_empty() {
        let sets = if question_sets.is_empty() {
            // Last-resort opaque defaults — real sets should come from Lindle plan.
            vec!["report".into(), "interview".into()]
        } else {
            question_sets.to_vec()
        };
        for set in sets {
            phases.push(CollectPhase {
                gate_id: format!("prepilot.collect.{set}"),
                skill: "prepilot.ask".into(),
                set,
            });
        }
    }

    let review_gate = plan
        .get("reviewGateId")
        .or_else(|| plan.get("review_gate_id"))
        .and_then(|v| v.as_str())
        .unwrap_or(FALLBACK_REVIEW_GATE)
        .to_string();
    let synthesize_skill = plan
        .get("synthesizeSkill")
        .or_else(|| plan.get("synthesize_skill"))
        .and_then(|v| v.as_str())
        .unwrap_or("prepilot.synthesize")
        .to_string();
    (phases, review_gate, synthesize_skill)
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
                plan: None,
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
            // Nested section objects (report/interview) merge one level deep.
            for (k, v) in src {
                if let (Some(Value::Object(existing)), Value::Object(add)) =
                    (dst.get(k).cloned(), v)
                {
                    let mut merged = existing;
                    for (ik, iv) in add {
                        merged.insert(ik.clone(), iv.clone());
                    }
                    dst.insert(k.clone(), Value::Object(merged));
                } else {
                    dst.insert(k.clone(), v.clone());
                }
            }
        }
        other if !other.is_null() => {
            dst.insert("batch".into(), other.clone());
        }
        _ => {}
    }
}
