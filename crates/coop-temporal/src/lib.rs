//! Temporal ContractPipeline (v1 = draft).

pub mod activities;
pub mod adapters;
pub mod domain;
pub mod error;
pub mod ports;
pub mod saga;
pub mod journey;
pub mod workflows;

pub use activities::CoopActivities;
pub use domain::{
    ContractPipelineInput, ContractPipelineResult, DraftPackage, GateCommand, GateDecision,
    GateDecisionKind, HopResult, HopStatus, CONTRACT_PIPELINE_DRAFT, TASK_QUEUE,
};
pub use error::{Error, Result as CoopTemporalResult};
pub use journey::{event_names, events, next_event, resolve_sequence, stage_for, ResolvedSequence, SequenceHop};
pub use workflows::ContractPipeline;
