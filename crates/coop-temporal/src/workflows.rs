//! Temporal process manager — executes ContractPipeline **Saga** skeleton.
//! Decisions: `saga` + `domain` (Strategy / State / Command).

use std::time::Duration;

use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::{
    ActivityOptions, SyncWorkflowContext, WorkflowContext, WorkflowContextView, WorkflowResult,
};

use crate::activities::CoopActivities;
use crate::domain::{
    ContractPipelineInput, ContractPipelineResult, Fleet, GateCommand, GateStrategy, Hop,
    RunSequenceArgs,
};
use crate::saga::{self, SagaStep, StageFork};

#[workflow]
pub struct ContractPipeline {
    input: ContractPipelineInput,
    fleet: Option<Fleet>,
    gate: Option<GateCommand>,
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
        let phase = saga::draft_phase();

        // 1. Fleet aggregate
        let fleet = ctx
            .execute_activity(CoopActivities::load_fleet, input.fleet_id.clone(), opts.clone())
            .await?;
        ctx.state_mut(|s| s.fleet = Some(fleet.clone()));

        let mut hops: Vec<Hop> = Vec::new();
        let data = input.stage_data();

        // 2. Draft stage hops (Coop template)
        let stage = ctx
            .execute_activity(
                CoopActivities::run_sequence_stage,
                RunSequenceArgs {
                    on: phase.sequence_on().into(),
                    data: data.clone(),
                    dry_run: false,
                    review_comment: None,
                },
                opts.clone(),
            )
            .await?;
        hops.extend(stage.hops.clone());
        if matches!(saga::after_stage_hops(&stage), StageFork::Abort) {
            return Ok(saga::abort_stage(&input, hops));
        }
        let mut stage_next = stage.next;

        // 3–4. Await Gate Command → Strategy (one redo allowed)
        for attempt in 0..2 {
            let gate = {
                ctx.state_mut(|s| s.gate = None);
                ctx.wait_condition(|s| s.gate.is_some()).await?;
                ctx.state(|s| s.gate.clone()).expect("gate")
            };
            let strategy = gate.strategy(&fleet, stage_next.clone());
            match saga::after_gate(&input, hops, gate, strategy) {
                SagaStep::Done(result) => return Ok(result),
                SagaStep::RedoDraft {
                    comment,
                    hops: h,
                    gate: _,
                } if attempt == 0 => {
                    hops = h;
                    let redo = ctx
                        .execute_activity(
                            CoopActivities::run_sequence_stage,
                            RunSequenceArgs {
                                on: phase.sequence_on().into(),
                                data: data.clone(),
                                dry_run: false,
                                review_comment: Some(comment),
                            },
                            opts.clone(),
                        )
                        .await?;
                    hops.extend(redo.hops);
                    stage_next = redo.next.or(stage_next);
                }
                SagaStep::RedoDraft { hops: h, gate, .. } => {
                    // Second changes → reject (v1)
                    return Ok(saga::after_gate(
                        &input,
                        h,
                        gate,
                        GateStrategy::Reject,
                    ).expect_done());
                }
            }
        }

        unreachable!("saga loop exhausted")
    }

    #[signal(name = "GateDecision")]
    pub fn gate_decision(&mut self, _ctx: &mut SyncWorkflowContext<Self>, cmd: GateCommand) {
        self.gate = Some(cmd.normalize());
    }
}

impl SagaStep {
    fn expect_done(self) -> ContractPipelineResult {
        match self {
            SagaStep::Done(r) => r,
            SagaStep::RedoDraft { .. } => panic!("expected terminal saga step"),
        }
    }
}
