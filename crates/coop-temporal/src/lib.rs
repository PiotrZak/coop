//! Temporal **ContractPipeline** (v1 = draft) — DDD process BC + Saga.
//!
//! | Module | Pattern / role |
//! |--------|----------------|
//! | `domain` | DDD language: Fleet, Gate **Command**, phase **State**, gate **Strategy** |
//! | `saga` | Saga / Template Method decisions (pure) |
//! | `ports` | Outbound port into Coop |
//! | `adapters` | **Adapter** (+ Facade) over Coop HTTP |
//! | `activities` / `workflows` | Temporal adapters / process manager |
//!
//! Hop tables stay in Coop `journey.rs`. Deal artifacts stay in Lindle.

pub mod activities;
pub mod adapters;
pub mod domain;
pub mod ports;
pub mod saga;
pub mod workflows;

pub use activities::CoopActivities;
pub use domain::{
    ContractPipelineInput, ContractPipelineResult, GateCommand, GateDecision, GateDecisionKind,
    HopResult, CONTRACT_PIPELINE_DRAFT, TASK_QUEUE,
};
pub use workflows::ContractPipeline;
