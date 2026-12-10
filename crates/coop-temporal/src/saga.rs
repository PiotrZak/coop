//! Saga / process manager rules for ContractPipeline (draft phase).
//!
//! Template Method: fixed skeleton (run stage → await gate → apply strategy →
//! complete | reject | redo). Temporal workflow executes the skeleton; this
//! module owns the pure decisions so hop tables stay in Coop.

use crate::domain::{
    ContractPipelineInput, ContractPipelineResult, GateCommand, GateStrategy, Hop, PipelinePhase,
    PipelineStatus, SequenceStageResult,
};

/// After machine hops: either wait for human gate or fail the saga.
pub fn after_stage_hops(stage: &SequenceStageResult) -> StageFork {
    if stage.ok {
        StageFork::AwaitGate
    } else {
        StageFork::Abort
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageFork {
    AwaitGate,
    Abort,
}

/// Apply gate Strategy → saga terminal or redo.
pub fn after_gate(
    input: &ContractPipelineInput,
    hops: Vec<Hop>,
    gate: GateCommand,
    strategy: GateStrategy,
) -> SagaStep {
    match strategy {
        GateStrategy::Complete { next } => SagaStep::Done(input.result(
            PipelineStatus::Completed,
            hops,
            Some(gate),
            next,
        )),
        GateStrategy::Reject | GateStrategy::Unauthorized => SagaStep::Done(input.result(
            PipelineStatus::Rejected,
            hops,
            Some(gate),
            None,
        )),
        GateStrategy::RedoDraft { comment } => SagaStep::RedoDraft { comment, hops, gate },
    }
}

#[derive(Debug, Clone)]
pub enum SagaStep {
    Done(ContractPipelineResult),
    RedoDraft {
        comment: String,
        hops: Vec<Hop>,
        gate: GateCommand,
    },
}

pub fn abort_stage(input: &ContractPipelineInput, hops: Vec<Hop>) -> ContractPipelineResult {
    input.result(PipelineStatus::Rejected, hops, None, None)
}

pub fn timeout_stage(input: &ContractPipelineInput, hops: Vec<Hop>) -> ContractPipelineResult {
    input.result(PipelineStatus::TimedOut, hops, None, None)
}

/// Force-reject after a second `changes` request (v1).
pub fn reject_gate(
    input: &ContractPipelineInput,
    hops: Vec<Hop>,
    gate: GateCommand,
) -> ContractPipelineResult {
    input.result(PipelineStatus::Rejected, hops, Some(gate), None)
}

pub fn draft_phase() -> PipelinePhase {
    PipelinePhase::Draft
}
