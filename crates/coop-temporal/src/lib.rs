//! Temporal ContractPipeline + TenantOnboarding + PrePilotAnalysis.

pub mod activities;
pub mod adapters;
pub mod domain;
pub mod error;
pub mod onboard;
pub mod ports;
pub mod prepilot;
pub mod saga;
pub mod workflows;

pub use activities::CoopActivities;
pub use domain::{
    ContractPipelineInput, ContractPipelineResult, DraftPackage, GateCommand, GateDecision,
    GateDecisionKind, HopResult, HopStatus, InvokeSkillArgs, CONTRACT_PIPELINE_DRAFT, TASK_QUEUE,
};
pub use error::{Error, Result as CoopTemporalResult};
pub use onboard::{TenantOnboarding, TenantOnboardingInput, TenantOnboardingResult, REVIEW_TENANT};
pub use prepilot::{
    AnswerBatch, PrePilotAnalysis, PrePilotAnalysisInput, PrePilotAnalysisResult, COLLECT_INTERVIEW,
    COLLECT_REPORT, REVIEW_CONCLUSION,
};
pub use workflows::ContractPipeline;
