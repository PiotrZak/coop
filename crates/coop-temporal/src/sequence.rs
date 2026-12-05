//! Parse `procurement.sequence` task payloads into stage results (no HTTP).

use serde_json::Value;

use crate::types::{HopResult, SequenceStageResult};

pub fn extract_sequence_payload(task: &Value) -> Value {
    if let Some(data) = task.pointer("/artifact/data") {
        if data.get("hops").is_some() || data.get("on").is_some() {
            return data.clone();
        }
    }
    if task.get("hops").is_some() {
        return task.clone();
    }
    task.clone()
}

pub fn parse_stage(stage: &Value, dry_run: bool) -> SequenceStageResult {
    let hops: Vec<HopResult> = stage
        .get("hops")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|h| HopResult {
            hop_id: h
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            skill: h
                .get("skill")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            target_agent: h
                .get("target_agent")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            status: h
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            artifact: h.get("result").cloned().unwrap_or(Value::Null),
        })
        .collect();

    let failed = hops.iter().any(|h| h.status == "error");
    SequenceStageResult {
        on: stage
            .get("on")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        next: stage
            .get("next")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        dry_run,
        awaiting_human: stage
            .get("awaiting_human")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        hops,
        ok: !failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_artifact_data() {
        let task = json!({
            "artifact": { "data": { "on": "contract.pipeline.draft", "hops": [] } }
        });
        let stage = extract_sequence_payload(&task);
        assert_eq!(stage["on"], "contract.pipeline.draft");
    }

    #[test]
    fn parse_marks_error_hops_not_ok() {
        let stage = json!({
            "hops": [{ "id": "1", "skill": "x", "target_agent": "y", "status": "error" }]
        });
        assert!(!parse_stage(&stage, true).ok);
    }
}
