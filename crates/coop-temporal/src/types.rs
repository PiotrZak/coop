use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const TASK_QUEUE: &str = "procurement";

/// Matches `journey.rs` / `procurement.sequence` `on` for Stage 02 draft.
pub const CONTRACT_PIPELINE_DRAFT: &str = "contract.pipeline.draft";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractPipelineInput {
    pub fleet_id: String,
    pub run_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(default)]
    pub data: Value,
}

impl ContractPipelineInput {
    pub fn workflow_id(&self) -> String {
        format!("proc:{}:contract:{}", self.fleet_id, self.run_key)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GateDecisionKind {
    Approve,
    Reject,
    Changes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateDecision {
    pub gate_id: String,
    pub decision: GateDecisionKind,
    pub actor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HopResult {
    pub hop_id: String,
    pub skill: String,
    pub target_agent: String,
    pub status: String,
    #[serde(default)]
    pub artifact: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStatus {
    Completed,
    Rejected,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractPipelineResult {
    pub workflow_id: String,
    pub fleet_id: String,
    pub run_key: String,
    pub stage: String,
    pub status: PipelineStatus,
    pub hops: Vec<HopResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<GateDecision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetSnapshot {
    pub id: String,
    pub speakers: Vec<String>,
    pub systems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSequenceArgs {
    pub on: String,
    pub data: Value,
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SequenceStageResult {
    pub on: Option<String>,
    pub next: Option<String>,
    pub dry_run: bool,
    pub awaiting_human: Option<String>,
    pub hops: Vec<HopResult>,
    pub ok: bool,
}
