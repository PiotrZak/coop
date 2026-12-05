//! DDD model — procurement Contract Pipeline ubiquitous language (this BC: process).
//! Deal content (MSA/DPA bodies) stays in Lindle; Coop owns Fleet + hop recipes.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const TASK_QUEUE: &str = "procurement";
pub const CONTRACT_PIPELINE_DRAFT: &str = "contract.pipeline.draft";
pub const REVIEW_DRAFTS: &str = "human.review_drafts";

/// Start command for one ContractPipeline run.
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

    pub fn stage_data(&self) -> Value {
        let mut data = if self.data.is_object() {
            self.data.clone()
        } else {
            json!({})
        };
        if let Some(obj) = data.as_object_mut() {
            if let Some(cid) = &self.contract_id {
                obj.insert("contractId".into(), json!(cid));
            }
            if let Some(tid) = &self.tenant_id {
                obj.insert("tenantId".into(), json!(tid));
            }
            obj.insert("fleetId".into(), json!(&self.fleet_id));
        }
        data
    }

    pub fn result(
        &self,
        status: PipelineStatus,
        hops: Vec<Hop>,
        gate: Option<GateCommand>,
        next: Option<String>,
    ) -> ContractPipelineResult {
        ContractPipelineResult {
            workflow_id: self.workflow_id(),
            fleet_id: self.fleet_id.clone(),
            run_key: self.run_key.clone(),
            stage: PipelinePhase::Draft.as_str().into(),
            status,
            hops,
            gate,
            next,
        }
    }
}

/// State — pipeline phase (v1 only uses Draft → terminal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelinePhase {
    Draft,
}

impl PipelinePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
        }
    }

    pub fn sequence_on(self) -> &'static str {
        match self {
            Self::Draft => CONTRACT_PIPELINE_DRAFT,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStatus {
    Completed,
    Rejected,
    TimedOut,
}

/// Command — human gate decision (Temporal signal payload).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateCommand {
    pub gate_id: String,
    pub decision: GateDecisionKind,
    pub actor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// Alias kept for Temporal signal name / CLI compatibility.
pub type GateDecision = GateCommand;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GateDecisionKind {
    Approve,
    Reject,
    Changes,
}

impl GateCommand {
    pub fn normalize(mut self) -> Self {
        self.gate_id = match self.gate_id.as_str() {
            "4" | "human.review_drafts" | "review_drafts" => REVIEW_DRAFTS.into(),
            other => other.to_string(),
        };
        self
    }
}

/// Strategy — what the saga does after a gate command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateStrategy {
    Complete { next: Option<String> },
    Reject,
    RedoDraft { comment: String },
    Unauthorized,
}

impl GateCommand {
    /// Strategy pattern: map decision (+ fleet ACL) → saga action.
    pub fn strategy(&self, fleet: &Fleet, stage_next: Option<String>) -> GateStrategy {
        if !fleet.allows_speaker(&self.actor) {
            return GateStrategy::Unauthorized;
        }
        match self.decision {
            GateDecisionKind::Approve => GateStrategy::Complete {
                next: stage_next.or_else(|| Some("contract.pipeline.negotiate".into())),
            },
            GateDecisionKind::Reject => GateStrategy::Reject,
            GateDecisionKind::Changes => GateStrategy::RedoDraft {
                comment: self
                    .comment
                    .clone()
                    .unwrap_or_else(|| "changes requested".into()),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hop {
    pub hop_id: String,
    pub skill: String,
    pub target_agent: String,
    pub status: String,
    #[serde(default)]
    pub artifact: Value,
}

/// Alias for older call sites / JSON.
pub type HopResult = Hop;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractPipelineResult {
    pub workflow_id: String,
    pub fleet_id: String,
    pub run_key: String,
    pub stage: String,
    pub status: PipelineStatus,
    pub hops: Vec<Hop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<GateCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

/// Fleet aggregate (roster) — speakers approve gates; systems are invoked.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fleet {
    pub id: String,
    pub speakers: Vec<String>,
    pub systems: Vec<String>,
}

pub type FleetSnapshot = Fleet;

impl Fleet {
    pub fn from_json(fleet_id: &str, body: &Value) -> anyhow::Result<Self> {
        let id = body
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(fleet_id)
            .to_string();
        let mut speakers = Vec::new();
        let mut systems = Vec::new();
        for a in body
            .get("agents")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let aid = a.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            match a.get("role").and_then(|v| v.as_str()).unwrap_or("") {
                "agent" => speakers.push(aid),
                "system" => systems.push(aid),
                _ => {}
            }
        }
        if speakers.is_empty() {
            anyhow::bail!("fleet `{id}` has no speakers (role: agent)");
        }
        if !systems.iter().any(|s| s == "procurement-orchestrator") {
            anyhow::bail!("fleet `{id}` missing system `procurement-orchestrator`");
        }
        Ok(Self {
            id,
            speakers,
            systems,
        })
    }

    pub fn allows_speaker(&self, actor: &str) -> bool {
        self.speakers.iter().any(|a| a == actor)
    }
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
    pub hops: Vec<Hop>,
    pub ok: bool,
}

impl SequenceStageResult {
    pub fn from_task(task: &Value, dry_run: bool) -> Self {
        let stage = task
            .pointer("/artifact/data")
            .filter(|d| d.get("hops").is_some() || d.get("on").is_some())
            .cloned()
            .or_else(|| task.get("hops").map(|_| task.clone()))
            .unwrap_or_else(|| task.clone());

        let hops: Vec<Hop> = stage
            .get("hops")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(|h| Hop {
                hop_id: h.get("id").and_then(|v| v.as_str()).unwrap_or("").into(),
                skill: h.get("skill").and_then(|v| v.as_str()).unwrap_or("").into(),
                target_agent: h
                    .get("target_agent")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .into(),
                status: h.get("status").and_then(|v| v.as_str()).unwrap_or("").into(),
                artifact: h.get("result").cloned().unwrap_or(Value::Null),
            })
            .collect();
        let ok = hops.iter().all(|h| h.status != "error");
        Self {
            on: stage.get("on").and_then(|v| v.as_str()).map(str::to_string),
            next: stage.get("next").and_then(|v| v.as_str()).map(str::to_string),
            dry_run,
            awaiting_human: stage
                .get("awaiting_human")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            hops,
            ok,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_requires_orchestrator() {
        let body = json!({"agents":[{"id":"agent-a","role":"agent"}]});
        assert!(Fleet::from_json("x", &body).is_err());
    }

    #[test]
    fn gate_strategy_approve_and_redo() {
        let fleet = Fleet {
            id: "procurement".into(),
            speakers: vec!["agent-a".into()],
            systems: vec!["procurement-orchestrator".into()],
        };
        let approve = GateCommand {
            gate_id: "4".into(),
            decision: GateDecisionKind::Approve,
            actor: "agent-a".into(),
            comment: None,
        }
        .normalize();
        assert!(matches!(
            approve.strategy(&fleet, None),
            GateStrategy::Complete { .. }
        ));

        let changes = GateCommand {
            gate_id: REVIEW_DRAFTS.into(),
            decision: GateDecisionKind::Changes,
            actor: "agent-a".into(),
            comment: Some("fix dpa".into()),
        };
        assert_eq!(
            changes.strategy(&fleet, None),
            GateStrategy::RedoDraft {
                comment: "fix dpa".into()
            }
        );

        let stranger = GateCommand {
            gate_id: REVIEW_DRAFTS.into(),
            decision: GateDecisionKind::Approve,
            actor: "nobody".into(),
            comment: None,
        };
        assert_eq!(stranger.strategy(&fleet, None), GateStrategy::Unauthorized);
    }
}
