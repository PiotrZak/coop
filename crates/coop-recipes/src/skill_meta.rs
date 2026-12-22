//! Tool-arg shaping from MCP `tools/list` schemas (no hardcoded tool catalog).

use serde_json::{Map, Value};

const INTERNAL_KEYS: &[&str] = &["prior_hops", "tenant_id", "tenantId", "tenant"];

/// Subset of an MCP tool descriptor used to shape hop args.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolSchema {
    pub properties: Vec<String>,
    pub required: Vec<String>,
    pub write: bool,
}

impl ToolSchema {
    pub fn from_mcp_tool(tool: &Value) -> Option<Self> {
        let name = tool.get("name").and_then(|v| v.as_str())?;
        if name.is_empty() {
            return None;
        }
        let properties = tool
            .pointer("/inputSchema/properties")
            .and_then(|v| v.as_object())
            .map(|obj| obj.keys().cloned().collect())
            .unwrap_or_default();
        let required = tool
            .pointer("/inputSchema/required")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let read_only = tool
            .pointer("/annotations/readOnlyHint")
            .and_then(|v| v.as_bool());
        let destructive = tool
            .pointer("/annotations/destructiveHint")
            .and_then(|v| v.as_bool());
        Some(Self {
            properties,
            required,
            write: destructive == Some(true) || read_only == Some(false),
        })
    }

    pub fn accepts(&self, key: &str) -> bool {
        self.properties.iter().any(|k| k == key)
    }
}

fn key_in(keys: &[&str], key: &str) -> bool {
    keys.contains(&key)
}

fn present(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty(),
        _ => true,
    }
}

fn fill_alias(map: &mut Map<String, Value>, key: &str, alts: &[&str]) {
    if map.get(key).is_some_and(present) {
        return;
    }
    for alt in alts {
        if let Some(v) = map.get(*alt).cloned().filter(present) {
            map.insert(key.into(), v);
            return;
        }
    }
}

/// Build tool args from shared payload + optional per-item override.
/// When a schema is present, keep only declared properties and require listed fields.
pub fn build_tool_args(
    schema: Option<&ToolSchema>,
    shared: &Value,
    item: Option<&Value>,
) -> Result<Value, String> {
    let mut map = Map::new();
    if let Some(obj) = shared.as_object() {
        for (k, v) in obj {
            if key_in(INTERNAL_KEYS, k) {
                continue;
            }
            map.insert(k.clone(), v.clone());
        }
    }
    if let Some(schema) = schema {
        if schema.accepts("days") && !schema.accepts("days_ahead") {
            if let Some(d) = map.remove("days_ahead") {
                map.entry("days".to_string()).or_insert(d);
            }
        }
    }
    if let Some(item) = item {
        if let Some(obj) = item.as_object() {
            for (k, v) in obj {
                map.insert(k.clone(), v.clone());
            }
        }
    }

    if let Some(schema) = schema {
        for req in &schema.required {
            match req.as_str() {
                "vendor_name" => fill_alias(&mut map, req, &["supplier_name", "name", "title"]),
                "supplier_id" => fill_alias(&mut map, req, &["id", "supplier_name", "name"]),
                "contract_id" => fill_alias(&mut map, req, &["id"]),
                "supplier_name" => fill_alias(&mut map, req, &["vendor_name", "name"]),
                _ => {}
            }
        }
        if !schema.properties.is_empty() {
            map.retain(|k, _| schema.accepts(k));
        }
        for req in &schema.required {
            if !map.get(req).is_some_and(present) {
                return Err(format!("missing required argument `{req}`"));
            }
        }
    }
    Ok(Value::Object(map))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema(properties: &[&str], required: &[&str]) -> ToolSchema {
        ToolSchema {
            properties: properties.iter().map(|s| (*s).to_string()).collect(),
            required: required.iter().map(|s| (*s).to_string()).collect(),
            write: false,
        }
    }

    #[test]
    fn schema_renames_days_and_drops_junk() {
        let shared = json!({"tenant_id":"acme","days_ahead":90,"query":"it","limit":5,"foo":1});
        let schema = schema(
            &[
                "query",
                "country",
                "status",
                "category",
                "min_value",
                "days",
                "limit",
            ],
            &[],
        );
        let args = build_tool_args(Some(&schema), &shared, None).unwrap();
        assert_eq!(args["days"], 90);
        assert_eq!(args["query"], "it");
        assert!(args.get("foo").is_none());
        assert!(args.get("tenant_id").is_none());
        assert!(args.get("days_ahead").is_none());
    }

    #[test]
    fn required_vendor_name_from_alias() {
        let schema = schema(
            &["vendor_name", "supplier_name", "supplier_id", "name"],
            &["vendor_name"],
        );
        let err = build_tool_args(Some(&schema), &json!({}), None).unwrap_err();
        assert!(err.contains("vendor_name"));
        let ok = build_tool_args(
            Some(&schema),
            &json!({}),
            Some(&json!({"vendor_name": "Acme"})),
        )
        .unwrap();
        assert_eq!(ok["vendor_name"], "Acme");
    }

    #[test]
    fn write_from_mcp_annotations() {
        let write = ToolSchema::from_mcp_tool(&json!({
            "name": "rfq_create",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": false}
        }))
        .unwrap();
        let read = ToolSchema::from_mcp_tool(&json!({
            "name": "list-all-suppliers",
            "inputSchema": {"type": "object", "properties": {"limit": {"type": "integer"}}},
            "annotations": {"readOnlyHint": true}
        }))
        .unwrap();
        assert!(write.write);
        assert!(!read.write);
    }

    #[test]
    fn missing_schema_passes_caller_args() {
        let args = build_tool_args(
            None,
            &json!({"query":"steel","supplier_name":"Acme","tenant_id":"acme"}),
            None,
        )
        .unwrap();
        assert_eq!(args["query"], "steel");
        assert_eq!(args["supplier_name"], "Acme");
        assert!(args.get("tenant_id").is_none());
    }
}
