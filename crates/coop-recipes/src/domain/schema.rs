//! Tool schema value object and configurable argument-shaping rules.

use serde_json::{Map, Value};

/// Subset of a tool descriptor used to shape hop arguments.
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

/// Rename `from` → `to` when schema accepts `to` and does not accept `from`.
#[derive(Clone, Copy, Debug)]
pub struct FieldRename {
    pub from: &'static str,
    pub to: &'static str,
}

/// Fallback alias keys when a required field is absent or empty.
#[derive(Clone, Copy, Debug)]
pub struct FieldAliasRule {
    pub field: &'static str,
    pub aliases: &'static [&'static str],
}

/// Domain-neutral configurable argument-shaping rules.
///
/// Defaults are empty so new workflows do not inherit another domain's aliases;
/// bounded contexts provide their own preset (e.g. `procurement::rules::arg_rules()`).
#[derive(Clone, Debug, Default)]
pub struct ArgRules {
    pub internal_keys: &'static [&'static str],
    pub renames: &'static [FieldRename],
    pub required_aliases: &'static [FieldAliasRule],
}

impl ArgRules {
    pub const fn empty() -> Self {
        Self {
            internal_keys: &[],
            renames: &[],
            required_aliases: &[],
        }
    }

    fn aliases_for(&self, field: &str) -> &'static [&'static str] {
        self.required_aliases
            .iter()
            .find(|r| r.field == field)
            .map(|r| r.aliases)
            .unwrap_or(&[])
    }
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

/// Build tool args using configurable [`ArgRules`].
/// When a schema is present, retains only declared properties and validates required fields.
pub fn build_tool_args_with_rules(
    schema: Option<&ToolSchema>,
    shared: &Value,
    item: Option<&Value>,
    rules: &ArgRules,
) -> Result<Value, String> {
    let mut map = Map::new();
    if let Some(obj) = shared.as_object() {
        for (k, v) in obj {
            if rules.internal_keys.contains(&k.as_str()) {
                continue;
            }
            map.insert(k.clone(), v.clone());
        }
    }
    if let Some(schema) = schema {
        for rename in rules.renames {
            if schema.accepts(rename.to) && !schema.accepts(rename.from) {
                if let Some(v) = map.remove(rename.from) {
                    map.entry(rename.to.to_string()).or_insert(v);
                }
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
            let alts = rules.aliases_for(req);
            if !alts.is_empty() {
                fill_alias(&mut map, req, alts);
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

/// Convenience wrapper using [`ArgRules::default`].
pub fn build_tool_args(
    schema: Option<&ToolSchema>,
    shared: &Value,
    item: Option<&Value>,
) -> Result<Value, String> {
    build_tool_args_with_rules(schema, shared, item, &ArgRules::default())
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
    fn default_arg_rules_are_domain_neutral() {
        let shared = json!({"days_ahead": 90, "custom_key": "ok"});
        let s = schema(&["days", "custom_key"], &[]);
        let args = build_tool_args(Some(&s), &shared, None).unwrap();
        assert!(args.get("days").is_none());
        assert_eq!(args["custom_key"], "ok");
    }

    #[test]
    fn schema_renames_and_drops_internal_with_rules() {
        let rules = ArgRules {
            internal_keys: &["tenant_id"],
            renames: &[FieldRename {
                from: "days_ahead",
                to: "days",
            }],
            required_aliases: &[],
        };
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
        let args = build_tool_args_with_rules(Some(&schema), &shared, None, &rules).unwrap();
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
    fn custom_arg_rules_override_aliases() {
        let rules = ArgRules {
            internal_keys: &["internal"],
            renames: &[FieldRename {
                from: "window",
                to: "days",
            }],
            required_aliases: &[FieldAliasRule {
                field: "supplier_id",
                aliases: &["vendor_code"],
            }],
        };
        let s = schema(&["days", "supplier_id"], &["supplier_id"]);
        let args = build_tool_args_with_rules(
            Some(&s),
            &json!({"window": 30, "vendor_code": "V-1", "internal": true}),
            None,
            &rules,
        )
        .unwrap();
        assert_eq!(args["days"], 30);
        assert_eq!(args["supplier_id"], "V-1");
        assert!(args.get("internal").is_none());
    }
}
