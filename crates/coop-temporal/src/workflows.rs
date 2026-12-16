//! Temporal process manager — executes ContractPipeline **Saga** skeleton.
//! Decisions: `saga` + `domain` (Strategy / State / Command).

use std::time::Duration;

use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::{
    ActivityOptions, SyncWorkflowContext, WorkflowContext, WorkflowContextView, WorkflowResult,
};

use crate::activities::CoopActivities;
use crate::domain::{
    ContractPipelineInput, ContractPipelineResult, Fleet, GateCommand, Hop, RunSequenceArgs,
    GATE_TIMEOUT, REVIEW_DRAFTS,
};
use crate::saga::{self, SagaStep, StageFork};

/// Shared activity options (timeouts). Non-retryable kinds are set in [`crate::error::Error`].
pub fn activity_opts() -> ActivityOptions {
    ActivityOptions::with_start_to_close_timeout(Duration::from_secs(180))
        .heartbeat_timeout(Duration::from_secs(30))
        .build()
}

/// Onboard seed can take minutes (Neo4j graph + pilot users).
pub fn provision_activity_opts() -> ActivityOptions {
    ActivityOptions::with_start_to_close_timeout(Duration::from_secs(300))
        .heartbeat_timeout(Duration::from_secs(60))
        .build()
}

#[workflow]
pub struct ContractPipeline {
    input: ContractPipelineInput,
    fleet: Option<Fleet>,
    /// Gate currently awaited — signals for other gate ids are ignored.
    pending_gate: Option<String>,
    gate: Option<GateCommand>,
}

#[workflow_methods]
impl ContractPipeline {
    #[init]
    fn new(_ctx: &WorkflowContextView, input: ContractPipelineInput) -> Self {
        Self {
            input,
            fleet: None,
            pending_gate: None,
            gate: None,
        }
    }

    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>) -> WorkflowResult<ContractPipelineResult> {
        let input = ctx.state(|s| s.input.clone());
        let opts = activity_opts();
        let phase = saga::draft_phase();
        let on = phase.sequence_on();

        // 1. Fleet aggregate
        let fleet = ctx
            .execute_activity(
                CoopActivities::load_fleet,
                input.fleet_id.clone(),
                opts.clone(),
            )
            .await?;
        ctx.state_mut(|s| s.fleet = Some(fleet.clone()));

        let mut hops: Vec<Hop> = Vec::new();
        let data = input.stage_data();
        let mut stage_attempt: u32 = 0;

        // 2. Draft stage hops (Coop template)
        let stage = ctx
            .execute_activity(
                CoopActivities::run_sequence_stage,
                RunSequenceArgs {
                    on: on.into(),
                    data: data.clone(),
                    dry_run: false,
                    review_comment: None,
                    idempotency_key: Some(input.stage_idempotency_key(on, stage_attempt)),
                },
                opts.clone(),
            )
            .await?;
        hops.extend(stage.hops.clone());
        if matches!(saga::after_stage_hops(&stage), StageFork::Abort) {
            return Ok(saga::abort_stage(&input, hops));
        }
        let mut stage_next = stage.next;

        // 3–4. Await Gate Command → Strategy (one redo allowed).
        ctx.state_mut(|s| s.pending_gate = Some(REVIEW_DRAFTS.into()));
        let mut changes_used = false;
        loop {
            let timed_out = temporalio_sdk::workflows::select! {
                _ = ctx.timer(GATE_TIMEOUT) => true,
                _ = ctx.wait_condition(|s| s.gate.is_some()) => false,
            };
            if timed_out {
                ctx.state_mut(|s| s.pending_gate = None);
                return Ok(saga::timeout_stage(&input, hops));
            }
            let Some(gate) = ctx.state_mut(|s| s.gate.take()) else {
                continue;
            };

            let strategy = gate.strategy(&fleet, stage_next.clone());
            match saga::after_gate(&input, hops, gate, strategy) {
                SagaStep::Done(result) => {
                    ctx.state_mut(|s| s.pending_gate = None);
                    return Ok(result);
                }
                SagaStep::RedoDraft {
                    comment,
                    hops: h,
                    gate: _,
                } if !changes_used => {
                    changes_used = true;
                    hops = h;
                    stage_attempt += 1;
                    let redo = ctx
                        .execute_activity(
                            CoopActivities::run_sequence_stage,
                            RunSequenceArgs {
                                on: on.into(),
                                data: data.clone(),
                                dry_run: false,
                                review_comment: Some(comment),
                                idempotency_key: Some(
                                    input.stage_idempotency_key(on, stage_attempt),
                                ),
                            },
                            opts.clone(),
                        )
                        .await?;
                    if matches!(saga::after_stage_hops(&redo), StageFork::Abort) {
                        hops.extend(redo.hops);
                        ctx.state_mut(|s| s.pending_gate = None);
                        return Ok(saga::abort_stage(&input, hops));
                    }
                    hops.extend(redo.hops);
                    stage_next = redo.next.or(stage_next);
                    // Keep pending_gate = REVIEW_DRAFTS for the second wait.
                }
                SagaStep::RedoDraft { hops: h, gate, .. } => {
                    // Second changes → reject (v1)
                    ctx.state_mut(|s| s.pending_gate = None);
                    return Ok(saga::reject_gate(&input, h, gate));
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
