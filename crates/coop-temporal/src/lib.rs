//! Temporal ContractPipeline (v1 = draft).

pub mod activities;
pub mod adapters;
pub mod domain;
pub mod error;
pub mod ports;
pub mod saga;
pub mod workflows;

pub use activities::CoopActivities;
pub use domain::{
    ContractPipelineInput, ContractPipelineResult, DraftPackage, GateCommand, GateDecision,
    GateDecisionKind, HopResult, HopStatus, COOP_COMPANY, COOP_FLEET_ID, CONTRACT_PIPELINE_DRAFT,
    TASK_QUEUE,
};
pub use error::{Error, Result as CoopTemporalResult};
pub use workflows::ContractPipeline;
