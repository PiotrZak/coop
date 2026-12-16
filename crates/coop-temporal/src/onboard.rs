//! TenantOnboarding workflow — provision via Lindle `onboarding.provision`, then human gate.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::{
    SyncWorkflowContext, WorkflowContext, WorkflowContextView, WorkflowResult,
};

use crate::activities::CoopActivities;
use crate::domain::{
    Fleet, GateCommand, GateDecisionKind, InvokeSkillArgs, PipelineStatus, GATE_TIMEOUT,
};
use crate::workflows::{activity_opts, provision_activity_opts};

pub const REVIEW_TENANT: &str = "onboard.review_tenant";
pub const ONBOARDING_PROVISION: &str = "onboarding.provision";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantOnboardingInput {
    pub fleet_id: String,
    pub run_key: String,
    pub company: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(default = "default_seed_tier")]
    pub seed_tier: String,
    #[serde(default)]
    pub answer_pack: Value,
    /// Skip `onboard.review_tenant` after provision (form / auto path).
    #[serde(default)]
    pub auto_approve: bool,
}

fn default_seed_tier() -> String {
    "standard".into()
}

impl TenantOnboardingInput {
    pub fn workflow_id(&self) -> String {
        format!("proc:{}:onboard:{}", self.fleet_id, self.run_key)
    }

    pub fn provision_data(&self) -> Value {
        let mut m = serde_json::Map::new();
        m.insert("company".into(), json!(&self.company));
        m.insert("seedTier".into(), json!(&self.seed_tier));
        m.insert("answerPack".into(), self.answer_pack.clone());
        if let Some(tid) = &self.tenant_id {
            m.insert("tenantId".into(), json!(tid));
        }
        m.insert("fleetId".into(), json!(&self.fleet_id));
        Value::Object(m)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantOnboardingResult {
    pub workflow_id: String,
    pub fleet_id: String,
    pub run_key: String,
    pub status: PipelineStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    pub seed_tier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_summary: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<GateCommand>,
}

#[workflow]
pub struct TenantOnboarding {
    input: TenantOnboardingInput,
    fleet: Option<Fleet>,
    pending_gate: Option<String>,
    gate: Option<GateCommand>,
}

#[workflow_methods]
impl TenantOnboarding {
    #[init]
    fn new(_ctx: &WorkflowContextView, input: TenantOnboardingInput) -> Self {
        Self {
            input,
            fleet: None,
            pending_gate: None,
            gate: None,
        }
    }

    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>) -> WorkflowResult<TenantOnboardingResult> {
        let input = ctx.state(|s| s.input.clone());
        let opts = activity_opts();
        let provision_opts = provision_activity_opts();

        let fleet = ctx
            .execute_activity(
                CoopActivities::load_fleet,
                input.fleet_id.clone(),
                opts.clone(),
            )
            .await?;
        ctx.state_mut(|s| s.fleet = Some(fleet.clone()));

        let provision = ctx
            .execute_activity(
                CoopActivities::invoke_skill,
                InvokeSkillArgs {
                    skill: ONBOARDING_PROVISION.into(),
                    target_agent: "agents-http".into(),
                    data: input.provision_data(),
                },
                provision_opts,
            )
            .await?;

        let tenant_id = provision
            .get("tenantId")
            .or_else(|| provision.get("tenant_id"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| input.tenant_id.clone());

        let seed_summary = provision.get("seedSummary").cloned()
            .or_else(|| provision.get("seed_summary").cloned());

        let status_str = provision
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let phase = provision
            .get("phase")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let provision_failed = status_str.eq_ignore_ascii_case("error")
            || phase.eq_ignore_ascii_case("failed")
            || provision.get("error").is_some()
            || (seed_summary.is_none() && !status_str.eq_ignore_ascii_case("ok"));
        if provision_failed {
            return Ok(TenantOnboardingResult {
                workflow_id: input.workflow_id(),
                fleet_id: input.fleet_id.clone(),
                run_key: input.run_key.clone(),
                status: PipelineStatus::Rejected,
                tenant_id,
                seed_tier: input.seed_tier.clone(),
                seed_summary: Some(provision),
                gate: None,
            });
        }

        if input.auto_approve {
            return Ok(TenantOnboardingResult {
                workflow_id: input.workflow_id(),
                fleet_id: input.fleet_id,
                run_key: input.run_key,
                status: PipelineStatus::Completed,
                tenant_id,
                seed_tier: input.seed_tier,
                seed_summary,
                gate: None,
            });
        }

        ctx.state_mut(|s| s.pending_gate = Some(REVIEW_TENANT.into()));
        loop {
            let timed_out = temporalio_sdk::workflows::select! {
                _ = ctx.timer(GATE_TIMEOUT) => true,
                _ = ctx.wait_condition(|s| s.gate.is_some()) => false,
            };
            if timed_out {
                ctx.state_mut(|s| s.pending_gate = None);
                return Ok(TenantOnboardingResult {
                    workflow_id: input.workflow_id(),
                    fleet_id: input.fleet_id,
                    run_key: input.run_key,
                    status: PipelineStatus::TimedOut,
                    tenant_id,
                    seed_tier: input.seed_tier,
                    seed_summary,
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
                    return Ok(TenantOnboardingResult {
                        workflow_id: input.workflow_id(),
                        fleet_id: input.fleet_id,
                        run_key: input.run_key,
                        status: PipelineStatus::Completed,
                        tenant_id,
                        seed_tier: input.seed_tier,
                        seed_summary,
                        gate: Some(gate),
                    });
                }
                GateDecisionKind::Reject => {
                    ctx.state_mut(|s| s.pending_gate = None);
                    return Ok(TenantOnboardingResult {
                        workflow_id: input.workflow_id(),
                        fleet_id: input.fleet_id,
                        run_key: input.run_key,
                        status: PipelineStatus::Rejected,
                        tenant_id,
                        seed_tier: input.seed_tier,
                        seed_summary,
                        gate: Some(gate),
                    });
                }
                GateDecisionKind::Changes => {
                    // MVP: stay waiting for a later approve/reject signal.
                    continue;
                }
            }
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
