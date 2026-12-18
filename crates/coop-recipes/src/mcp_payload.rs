//! MCP tools/call payload peel + stub/quality heuristics (no skill catalogs).

use crate::sequence_outcome::HopQuality;
use serde_json::{json, Value};

/// Peel MCP `tools/call` payload from a hop's stored `result` (Task / artifact).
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

/// If MCP result has `isError: true`, return the error message.
pub fn hop_is_error(resp_result: &Value) -> Option<String> {
    let data = resp_result
        .pointer("/artifact/data")
        .or_else(|| resp_result.get("data"))
        .unwrap_or(resp_result);
    if data.get("isError").and_then(|v| v.as_bool()) == Some(true) {
        let msg = data
            .pointer("/content/0/text")
            .and_then(|t| t.as_str())
            .unwrap_or("tool returned isError");
        return Some(msg.to_string());
    }
    None
}

/// Extract list items from a prior hop MCP payload (`{tool, data: [...]}`).
pub fn extract_data_items(payload: &Value) -> Vec<Value> {
    if let Some(arr) = payload.get("data").and_then(|d| d.as_array()) {
        return arr.clone();
    }
    if let Some(arr) = payload.as_array() {
        return arr.clone();
    }
    Vec::new()
}

/// Default foreach max items per hop.
pub const FOREACH_CAP: usize = 10;

/// Pick field from item for the foreach arg name.
pub fn item_arg_value(item: &Value, field: &str) -> Option<Value> {
    item.get(field).cloned().or_else(|| {
        if field == "vendor_name" || field == "supplier_name" || field == "name" {
            item.get("supplier_name")
                .or_else(|| item.get("vendor_name"))
                .or_else(|| item.get("name"))
                .or_else(|| item.get("title"))
                .cloned()
        } else if field == "contract_id" || field == "id" {
            item.get("id").or_else(|| item.get("contract_id")).cloned()
        } else if field == "supplier_id" {
            item.get("supplier_id").or_else(|| item.get("id")).cloned()
        } else {
            None
        }
    })
}

pub fn tenant_from_data(data: &Value) -> Option<String> {
    data.get("tenant_id")
        .or_else(|| data.get("tenantId"))
        .or_else(|| data.get("tenant"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Stub / empty hop heuristics → [`HopQuality`].
pub fn classify_payload(skill: &str, payload: &Value) -> HopQuality {
    if payload.get("isError").and_then(|v| v.as_bool()) == Some(true) {
        return HopQuality::Failed;
    }
    if let Some(s) = payload.as_str() {
        if s.starts_with("ok:") {
            return HopQuality::Stubbed;
        }
    }
    if let Some(s) = payload.pointer("/content/0/text").and_then(|t| t.as_str()) {
        if s.starts_with("ok:") || (s.contains("ok:") && s.contains(skill)) {
            return HopQuality::Stubbed;
        }
        if s.starts_with("Error executing tool") {
            return HopQuality::Failed;
        }
    }
    if let Some(s) = payload
        .pointer("/structuredContent/result")
        .and_then(|t| t.as_str())
    {
        if s.starts_with("ok:") {
            return HopQuality::Stubbed;
        }
    }
    if payload.get("mock").and_then(|v| v.as_bool()) == Some(true)
        || payload.get("stub").and_then(|v| v.as_bool()) == Some(true)
    {
        return HopQuality::Stubbed;
    }
    if let Some(s) = payload.pointer("/content/0/text").and_then(|t| t.as_str()) {
        if let Ok(inner) = serde_json::from_str::<Value>(s) {
            if inner.get("stub").and_then(|v| v.as_bool()) == Some(true)
                || inner.get("mock").and_then(|v| v.as_bool()) == Some(true)
            {
                return HopQuality::Stubbed;
            }
        }
    }
    let _items = extract_data_items(
        &serde_json::from_str(
            payload
                .pointer("/content/0/text")
                .and_then(|t| t.as_str())
                .unwrap_or("{}"),
        )
        .unwrap_or_else(|_| payload.clone()),
    );
    if payload
        .pointer("/content/0/text")
        .and_then(|t| t.as_str())
        .is_some()
        && payload.get("isError") != Some(&json!(true))
    {
        return HopQuality::Real;
    }
    HopQuality::Real
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_ok_colon_stub() {
        let p = json!({"content":[{"type":"text","text":"ok:mock:tool"}]});
        assert_eq!(classify_payload("tool", &p), HopQuality::Stubbed);
    }

    #[test]
    fn classifies_explicit_stub_json() {
        let p = json!({"content":[{"type":"text","text":"{\"stub\":true,\"tool\":\"x\"}"}]});
        assert_eq!(classify_payload("x", &p), HopQuality::Stubbed);
    }

    #[test]
    fn peels_is_error() {
        let r = json!({"artifact":{"data":{"isError":true,"content":[{"text":"boom"}]}}});
        assert_eq!(hop_is_error(&r).as_deref(), Some("boom"));
    }
}
