//! Temporal ContractPipeline (v1 = draft). Hop tables stay in Coop `journey.rs`.
//!
//! `coop` = HTTP · `types` = domain DTOs · `activities`/`workflows` = Temporal adapters.

pub mod activities;
pub mod coop;
pub mod types;
pub mod workflows;

pub use activities::CoopActivities;
pub use types::{
    ContractPipelineInput, ContractPipelineResult, GateDecision, GateDecisionKind, HopResult,
    CONTRACT_PIPELINE_DRAFT, TASK_QUEUE,
};
pub use workflows::ContractPipeline;
