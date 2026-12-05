//! Temporal ContractPipeline (v1 = draft stage) for Coop.
//!
//! Layout (SOLID-ish, keep thin):
//! - `config` / `coop_client` — env + HTTP (DIP: activities depend on client)
//! - `fleet` / `sequence` / `gate` / `pipeline` — single-responsibility domain
//! - `activities` / `workflows` — Temporal adapters
//!
//! Hop tables stay in Coop `journey.rs`; this crate only owns *when*.

pub mod activities;
pub mod config;
pub mod coop_client;
pub mod fleet;
pub mod gate;
pub mod pipeline;
pub mod sequence;
pub mod types;
pub mod workflows;

pub use activities::CoopActivities;
pub use types::{
    ContractPipelineInput, ContractPipelineResult, GateDecision, GateDecisionKind, HopResult,
    CONTRACT_PIPELINE_DRAFT, TASK_QUEUE,
};
pub use workflows::ContractPipeline;
