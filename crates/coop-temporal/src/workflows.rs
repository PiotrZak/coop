//! ContractPipeline — durable *when* around Coop sequence + fleet gates.
//!
//! Hop tables stay in `journey.rs`; this workflow only sequences activities and gates.

use std::time::Duration;

use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::{
    ActivityOptions, SyncWorkflowContext, WorkflowContext, WorkflowContextView, WorkflowResult,
};

use crate::activities::CoopActivities;
use crate::gate::{self, is_approve, is_changes};
use crate::pipeline::{draft_result, stage_data};
use crate::types::{
    ContractPipelineInput, ContractPipelineResult, FleetSnapshot, GateDecision, HopResult,
    PipelineStatus, RunSequenceArgs, CONTRACT_PIPELINE_DRAFT,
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
            .execute_activity(
                CoopActivities::load_fleet,
                input.fleet_id.clone(),
                opts.clone(),
            )
            .await?;
        ctx.state_mut(|s| s.fleet = Some(fleet.clone()));

        let mut all_hops: Vec<HopResult> = Vec::new();
        let data = stage_data(&input);

        let stage = ctx
            .execute_activity(
                CoopActivities::run_sequence_stage,
                RunSequenceArgs {
                    on: CONTRACT_PIPELINE_DRAFT.into(),
                    data: data.clone(),
                    dry_run: false, // worker env COOP_DRY_RUN still applied inside activity
                    review_comment: None,
                },
                opts.clone(),
            )
            .await?;
        all_hops.extend(stage.hops);

        if !stage.ok {
            return Ok(draft_result(
                &input,
                PipelineStatus::Rejected,
                all_hops,
                None,
                None,
            ));
        }

        ctx.wait_condition(|s| s.gate.is_some()).await?;
        let mut gate = ctx.state(|s| s.gate.clone()).expect("gate set");

        if !fleet.allows_speaker(&gate.actor) {
            return Ok(draft_result(
                &input,
                PipelineStatus::Rejected,
                all_hops,
                Some(gate),
                None,
            ));
        }

        if is_changes(&gate) {
            ctx.state_mut(|s| s.gate = None);
            let redo = ctx
                .execute_activity(
                    CoopActivities::run_sequence_stage,
                    RunSequenceArgs {
                        on: CONTRACT_PIPELINE_DRAFT.into(),
                        data,
                        dry_run: false,
                        review_comment: Some(
                            gate.comment
                                .clone()
                                .unwrap_or_else(|| "changes requested".into()),
                        ),
                    },
                    opts,
                )
                .await?;
            all_hops.extend(redo.hops);

            ctx.wait_condition(|s| s.gate.is_some()).await?;
            gate = ctx.state(|s| s.gate.clone()).expect("gate set after redo");
            if !fleet.allows_speaker(&gate.actor) {
                return Ok(draft_result(
                    &input,
                    PipelineStatus::Rejected,
                    all_hops,
                    Some(gate),
                    None,
                ));
            }
        }

        if !is_approve(&gate) {
            return Ok(draft_result(
                &input,
                PipelineStatus::Rejected,
                all_hops,
                Some(gate),
                None,
            ));
        }

        Ok(draft_result(
            &input,
            PipelineStatus::Completed,
            all_hops,
            Some(gate),
            stage
                .next
                .or_else(|| Some("contract.pipeline.negotiate".into())),
        ))
    }

    #[signal(name = "GateDecision")]
    pub fn gate_decision(
        &mut self,
        _ctx: &mut SyncWorkflowContext<Self>,
        decision: GateDecision,
    ) {
        self.gate = Some(gate::normalize_decision(decision));
    }
}
