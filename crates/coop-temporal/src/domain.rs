//! Contract pipeline model — input, fleet, gate, hops.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub const TASK_QUEUE: &str = "procurement";
pub const CONTRACT_PIPELINE_DRAFT: &str = "contract.pipeline.draft";
pub const REVIEW_DRAFTS: &str = "human.review_drafts";
pub const GATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);

/// Opaque skill invoke (e.g. `onboarding.provision`) via Coop `/a2a`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvokeSkillArgs {
    pub skill: String,
    pub target_agent: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractPipelineInput {
    pub fleet_id: String,
    pub run_key: String,
    pub company: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant_id: Option<String>,
    #[serde(default)]
    pub package: DraftPackage,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub data: Value,
    /// Attribution only — not a permanent AuthZ grant (PLAN_AUTH_TRUST §8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coop_security: Option<Value>,
}

/// Opaque package for draft hops — Lindle refs only (no counterparty/deal aggregates).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DraftPackage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data_categories: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    #[serde(default, flatten)]
    pub extra: Map<String, Value>,
}

impl DraftPackage {
    pub fn for_company(company: &str) -> Self {
        let mut p = Self {
            record_count: Some(50_000),
            data_bytes: Some(12_000_000),
            data_categories: vec!["commercial".into(), "contact".into()],
            purpose: Some("Pilot spend analytics".into()),
            extra: Map::new(),
        };
        if !company.is_empty() {
            p.extra.insert("company".into(), json!(company));
        }
        p
    }

    fn to_data_value(&self) -> Value {
        let mut m = Map::new();
        if let Some(v) = self.record_count {
            m.insert("recordCount".into(), json!(v));
        }
        if let Some(v) = self.data_bytes {
            m.insert("dataBytes".into(), json!(v));
        }
        if !self.data_categories.is_empty() {
            m.insert("dataCategories".into(), json!(&self.data_categories));
        }
        if let Some(v) = &self.purpose {
            m.insert("purpose".into(), json!(v));
        }
        m.extend(self.extra.clone());
        Value::Object(m)
    }
}

impl ContractPipelineInput {
    pub fn workflow_id(&self) -> String {
        format!("proc:{}:contract:{}", self.fleet_id, self.run_key)
    }

    pub fn stage_idempotency_key(&self, on: &str, attempt: u32) -> String {
        format!("{}:{on}:a{attempt}", self.workflow_id())
    }

    pub fn stage_data(&self) -> Value {
        let mut data = self.package.to_data_value();
        if let Some(obj) = data.as_object_mut() {
            if let Some(over) = self.data.as_object() {
                obj.extend(over.clone());
            }
            if let Some(cid) = &self.contract_id {
                obj.insert("contractId".into(), json!(cid));
            }
            if let Some(tid) = &self.tenant_id {
                obj.insert("tenantId".into(), json!(tid));
            }
            obj.insert("fleetId".into(), json!(&self.fleet_id));
            obj.insert("company".into(), json!(&self.company));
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
            stage: "draft".into(),
            status,
            hops,
            gate,
            next,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelinePhase {
    Draft,
}

impl PipelinePhase {
    pub fn sequence_on(self) -> &'static str {
        CONTRACT_PIPELINE_DRAFT
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStatus {
    Completed,
    Rejected,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateCommand {
    pub gate_id: String,
    pub decision: GateDecisionKind,
    pub actor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

pub type GateDecision = GateCommand;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GateDecisionKind {
    Approve,
    Reject,
    Changes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateStrategy {
    Complete { next: Option<String> },
    Reject,
    RedoDraft { comment: String },
    Unauthorized,
}

impl GateCommand {
    pub fn normalize(mut self) -> Self {
        self.gate_id = match self.gate_id.as_str() {
            "4" | "human.review_drafts" | "review_drafts" => REVIEW_DRAFTS.into(),
            "onboard.review_tenant" | "review_tenant" => "onboard.review_tenant".into(),
            "prepilot.review" | "prepilot.review_conclusion" | "review_conclusion" => {
                "prepilot.review".into()
            }
            other => other.into(),
        };
        self
    }

    pub fn strategy(&self, fleet: &Fleet, stage_next: Option<String>) -> GateStrategy {
        if !fleet.allows_member(&self.actor) {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HopStatus {
    Ok,
    Error,
    #[serde(other)]
    Other,
}

impl HopStatus {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "ok" => Self::Ok,
            "error" => Self::Error,
            _ => Self::Other,
        }
    }
    pub fn is_error(self) -> bool {
        matches!(self, Self::Error)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hop {
    pub hop_id: String,
    pub skill: String,
    pub target_agent: String,
    pub status: HopStatus,
    #[serde(default)]
    pub artifact: Value,
}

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

/// Roster: gate ACL = membership (systems-only fleets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fleet {
    pub id: String,
    pub members: Vec<String>,
    pub systems: Vec<String>,
}

pub type FleetSnapshot = Fleet;

impl Fleet {
    pub fn from_json(fleet_id: &str, body: &Value) -> crate::error::Result<Self> {
        let id = body
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(fleet_id)
            .to_string();
        let mut members = Vec::new();
        let mut systems = Vec::new();
        for a in body
            .get("agents")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let aid = a
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if aid.is_empty() {
                continue;
            }
            members.push(aid.clone());
            match a.get("role").and_then(|v| v.as_str()).unwrap_or("system") {
                "system" | "agent" => systems.push(aid),
                _ => {}
            }
        }
        if members.is_empty() {
            return Err(crate::error::Error::fleet(&id, "has no members"));
        }
        // Any registered system on the fleet is enough (demo sequencer id optional).
        if systems.is_empty() {
            return Err(crate::error::Error::fleet(
                &id,
                "missing at least one system member",
            ));
        }
        Ok(Self {
            id,
            members,
            systems,
        })
    }

    pub fn allows_member(&self, actor: &str) -> bool {
        self.members.iter().any(|a| a == actor)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSequenceArgs {
    pub on: String,
    pub data: Value,
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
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
                status: HopStatus::parse(h.get("status").and_then(|v| v.as_str()).unwrap_or("")),
                artifact: h.get("result").cloned().unwrap_or(Value::Null),
            })
            .collect();
        Self {
            on: stage.get("on").and_then(|v| v.as_str()).map(str::to_string),
            next: stage
                .get("next")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            dry_run,
            awaiting_human: stage
                .get("awaiting_human")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            ok: hops.iter().all(|h| !h.status.is_error()),
            hops,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_membership() {
        let body = json!({
            "agents":[
                {"id":"operator","role":"system"},
                {"id":"lindle","role":"system"}
            ]
        });
        let f = Fleet::from_json("ProcureIQ", &body).unwrap();
        assert!(f.allows_member("operator"));
        assert!(!f.allows_member("nobody"));
        assert!(f.systems.iter().any(|s| s == "lindle"));
    }

    #[test]
    fn fleet_requires_system_not_orchestrator_id() {
        let no_system = json!({"agents":[{"id":"human-1","role":"speaker"}]});
        assert!(Fleet::from_json("x", &no_system).is_err());
        let with_system = json!({
            "agents":[{"id":"mas","role":"system"}]
        });
        assert!(Fleet::from_json("x", &with_system).is_ok());
    }

    #[test]
    fn defaults_and_package() {
        let input = ContractPipelineInput {
            fleet_id: "ProcureIQ".into(),
            run_key: "ctr:1".into(),
            company: "ProcureIQ".into(),
            contract_id: Some("ctr:1".into()),
            tenant_id: Some("tenant-a".into()),
            package: DraftPackage::for_company("ProcureIQ"),
            data: json!({"purpose": "Override"}),
            coop_security: None,
        };
        let d = input.stage_data();
        assert_eq!(d["fleetId"], "ProcureIQ");
        assert_eq!(d["company"], "ProcureIQ");
        assert_eq!(d["purpose"], "Override");
    }
}
