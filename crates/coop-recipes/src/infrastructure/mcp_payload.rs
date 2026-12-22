//! MCP `tools/call` payload extraction and stub/error classification adapters.

use crate::domain::{summarize_hops, HopQuality, PayloadClassifier, PayloadExtractor};
use serde_json::Value;

/// Default [`PayloadExtractor`] understanding Coop's MCP / A2A envelope shape.
#[derive(Clone, Copy, Debug, Default)]
pub struct McpPayloadExtractor;

impl PayloadExtractor for McpPayloadExtractor {
    fn tool_payload(&self, hop: &Value) -> Option<Value> {
        mcp_tool_payload(hop)
    }

    fn data_items(&self, payload: &Value) -> Vec<Value> {
        extract_data_items(payload)
    }

    fn coverage_countries(&self, payload: &Value) -> Vec<String> {
        payload
            .get("sources")
            .or_else(|| payload.pointer("/structuredContent/sources"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|row| {
                row.get("country")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .collect()
    }
}

/// Default [`PayloadClassifier`] detecting MCP errors and stub/mock markers.
#[derive(Clone, Copy, Debug, Default)]
pub struct McpPayloadClassifier;

impl PayloadClassifier for McpPayloadClassifier {
    fn classify(&self, skill: &str, payload: &Value) -> HopQuality {
        classify_payload(skill, payload)
    }
}

pub fn mcp_tool_payload(hop: &Value) -> Option<Value> {
    let data = hop
        .pointer("/result/artifact/data")
        .or_else(|| hop.pointer("/artifact/data"))
        .or_else(|| hop.get("result"))?;
    if let Some(s) = data
        .pointer("/structuredContent/result")
        .and_then(|v| v.as_str())
    {
        if let Ok(v) = serde_json::from_str::<Value>(s) {
            return Some(v);
        }
    }
    if let Some(text) = data.pointer("/content/0/text").and_then(|t| t.as_str()) {
        if let Ok(v) = serde_json::from_str::<Value>(text) {
            return Some(v);
        }
    }
    Some(data.clone())
}

pub fn hop_is_error(resp_result: &Value) -> Option<String> {
    let data = resp_result
        .pointer("/artifact/data")
        .or_else(|| resp_result.get("data"))
        .unwrap_or(resp_result);
    if data.get("isError").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    Some(
        data.pointer("/content/0/text")
            .and_then(|t| t.as_str())
            .unwrap_or("tool returned isError")
            .to_string(),
    )
}

pub fn extract_data_items(payload: &Value) -> Vec<Value> {
    payload
        .get("data")
        .and_then(|d| d.as_array())
        .or_else(|| payload.as_array())
        .cloned()
        .unwrap_or_default()
}

const ITEM_FIELD_ALIASES: &[(&str, &[&str])] = &[
    (
        "vendor_name",
        &["supplier_name", "vendor_name", "name", "title"],
    ),
    (
        "supplier_name",
        &["supplier_name", "vendor_name", "name", "title"],
    ),
    ("name", &["supplier_name", "vendor_name", "name", "title"]),
    ("contract_id", &["id", "contract_id"]),
    ("id", &["id", "contract_id"]),
    ("supplier_id", &["supplier_id", "id"]),
];

pub fn item_arg_value_with_aliases(
    item: &Value,
    field: &str,
    aliases: &[(&str, &[&str])],
) -> Option<Value> {
    item.get(field).cloned().or_else(|| {
        aliases
            .iter()
            .find(|(target, _)| *target == field)
            .and_then(|(_, keys)| keys.iter().find_map(|k| item.get(*k).cloned()))
    })
}

pub fn item_arg_value(item: &Value, field: &str) -> Option<Value> {
    item_arg_value_with_aliases(item, field, ITEM_FIELD_ALIASES)
}

fn search_body(payload: &Value) -> &Value {
    payload
        .get("structuredContent")
        .filter(|v| v.get("count").is_some() || v.get("processes").is_some())
        .unwrap_or(payload)
}

/// True when a search payload reports zero rows.
pub fn search_result_empty(hop: &Value) -> bool {
    let Some(payload) = mcp_tool_payload(hop) else {
        return false;
    };
    let payload = search_body(&payload);
    if let Some(n) = payload
        .get("count")
        .and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|i| i.max(0) as u64)))
    {
        return n == 0;
    }
    payload
        .get("processes")
        .and_then(|v| v.as_array())
        .is_some_and(|rows| rows.is_empty())
}

pub fn tenant_from_data(data: &Value) -> Option<String> {
    ["tenant_id", "tenantId", "tenant"]
        .iter()
        .find_map(|key| data.get(*key).and_then(|v| v.as_str()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn looks_stub(s: &str, skill: &str) -> bool {
    s.starts_with("ok:") || (s.contains("ok:") && s.contains(skill))
}

pub fn classify_payload(skill: &str, payload: &Value) -> HopQuality {
    if payload.get("isError").and_then(|v| v.as_bool()) == Some(true) {
        return HopQuality::Failed;
    }
    if payload.get("mock").and_then(|v| v.as_bool()) == Some(true)
        || payload.get("stub").and_then(|v| v.as_bool()) == Some(true)
    {
        return HopQuality::Stubbed;
    }
    if let Some(s) = payload.as_str() {
        if looks_stub(s, skill) {
            return HopQuality::Stubbed;
        }
    }
    for path in ["/content/0/text", "/structuredContent/result"] {
        if let Some(s) = payload.pointer(path).and_then(|t| t.as_str()) {
            if looks_stub(s, skill) {
                return HopQuality::Stubbed;
            }
            if path.starts_with("/content") && s.starts_with("Error executing tool") {
                return HopQuality::Failed;
            }
            if let Ok(inner) = serde_json::from_str::<Value>(s) {
                if inner.get("stub").and_then(|v| v.as_bool()) == Some(true)
                    || inner.get("mock").and_then(|v| v.as_bool()) == Some(true)
                {
                    return HopQuality::Stubbed;
                }
            }
        }
    }
    HopQuality::Real
}

/// Compact hop table from a sequence artifact JSON string (for Redis `hops_json`).
pub fn hops_summary_json(artifact_json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(artifact_json).ok()?;
    let hops = v
        .pointer("/artifact/data/hops")
        .or_else(|| v.pointer("/data/hops"))
        .or_else(|| v.get("hops"))?
        .as_array()?;
    serde_json::to_string(&summarize_hops(hops)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_stubs_and_errors() {
        assert_eq!(
            classify_payload("tool", &json!({"content":[{"text":"ok:mock:tool"}]})),
            HopQuality::Stubbed
        );
        assert_eq!(
            classify_payload("x", &json!({"content":[{"text":"{\"stub\":true}"}]})),
            HopQuality::Stubbed
        );
        let r = json!({"artifact":{"data":{"isError":true,"content":[{"text":"boom"}]}}});
        assert_eq!(hop_is_error(&r).as_deref(), Some("boom"));
    }

    #[test]
    fn detects_empty_search_payload() {
        let empty = json!({"result":{"artifact":{"data":{"structuredContent":{"count":0,"processes":[]}}}}});
        let hit = json!({"result":{"artifact":{"data":{"structuredContent":{"count":2,"processes":[{}]}}}}});
        assert!(search_result_empty(&empty));
        assert!(!search_result_empty(&hit));
    }

    #[test]
    fn hops_summary_from_sequence_artifact() {
        let raw = r#"{"artifact":{"data":{"hops":[
          {"id":"0.pull.suppliers","target_agent":"mcp-lindle","skill":"list-all-suppliers","status":"ok"},
          {"id":"0.push.ocds","target_agent":"pipeworx","skill":"oc_tender_search","status":"ok"}
        ]}}}"#;
        let s = hops_summary_json(raw).expect("summary");
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2);
        assert_eq!(v[0]["target_agent"], "mcp-lindle");
        assert_eq!(v[1]["target_agent"], "pipeworx");
    }
}
