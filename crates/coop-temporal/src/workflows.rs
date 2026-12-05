//! ContractPipeline — durable *when*; hop tables stay in Coop `journey.rs`.

use std::time::Duration;

use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::{
    ActivityOptions, SyncWorkflowContext, WorkflowContext, WorkflowContextView, WorkflowResult,
};

use crate::activities::CoopActivities;
use crate::types::{
    ContractPipelineInput, ContractPipelineResult, FleetSnapshot, GateDecision, GateDecisionKind,
    HopResult, PipelineStatus, RunSequenceArgs, CONTRACT_PIPELINE_DRAFT,
};

#[workflow]
pub struct ContractPipeline {
    input: ContractPipelineInput,
    fleet: Option<FleetSnapshot>,
    gate: Option<GateDecision>,
}

#[workflow_methods]
impl ContractPipeline {
    #[init]
    fn new(_ctx: &WorkflowContextView, input: ContractPipelineInput) -> Self {
        Self {
            input,
            fleet: None,
            gate: None,
        }
    }

    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>) -> WorkflowResult<ContractPipelineResult> {
        let input = ctx.state(|s| s.input.clone());
        let opts = ActivityOptions::start_to_close_timeout(Duration::from_secs(180));

        let fleet = ctx
            .execute_activity(CoopActivities::load_fleet, input.fleet_id.clone(), opts.clone())
            .await?;
        ctx.state_mut(|s| s.fleet = Some(fleet.clone()));

        let mut hops: Vec<HopResult> = Vec::new();
        let data = input.stage_data();
        let stage = ctx
            .execute_activity(
                CoopActivities::run_sequence_stage,
                RunSequenceArgs {
                    on: CONTRACT_PIPELINE_DRAFT.into(),
                    data: data.clone(),
                    dry_run: false,
                    review_comment: None,
                },
                opts.clone(),
            )
            .await?;
        hops.extend(stage.hops);

        if !stage.ok {
            return Ok(input.result(PipelineStatus::Rejected, hops, None, None));
        }

        ctx.wait_condition(|s| s.gate.is_some()).await?;
        let mut gate = ctx.state(|s| s.gate.clone()).expect("gate set");
        if !fleet.allows_speaker(&gate.actor) {
            return Ok(input.result(PipelineStatus::Rejected, hops, Some(gate), None));
        }

        if gate.decision == GateDecisionKind::Changes {
            ctx.state_mut(|s| s.gate = None);
            let redo = ctx
                .execute_activity(
                    CoopActivities::run_sequence_stage,
                    RunSequenceArgs {
                        on: CONTRACT_PIPELINE_DRAFT.into(),
                        data,
                        dry_run: false,
                        review_comment: Some(
                            gate.comment.clone().unwrap_or_else(|| "changes requested".into()),
                        ),
                    },
                    opts,
                )
                .await?;
            hops.extend(redo.hops);
            ctx.wait_condition(|s| s.gate.is_some()).await?;
            gate = ctx.state(|s| s.gate.clone()).expect("gate set after redo");
            if !fleet.allows_speaker(&gate.actor) {
                return Ok(input.result(PipelineStatus::Rejected, hops, Some(gate), None));
            }
        }

        if gate.decision != GateDecisionKind::Approve {
            return Ok(input.result(PipelineStatus::Rejected, hops, Some(gate), None));
        }

        Ok(input.result(
            PipelineStatus::Completed,
            hops,
            Some(gate),
            stage.next.or_else(|| Some("contract.pipeline.negotiate".into())),
        ))
    }

    #[signal(name = "GateDecision")]
    pub fn gate_decision(&mut self, _ctx: &mut SyncWorkflowContext<Self>, decision: GateDecision) {
        self.gate = Some(decision.normalize());
    }
}
