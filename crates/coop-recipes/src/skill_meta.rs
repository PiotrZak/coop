//! Procurement skill catalogs: arg allowlists, required fields, write tags, Pipeworx renames.

use serde_json::{Map, Value};

/// Skills that mutate state — require `dry_run` or `allow_writes` + human gate upstream.
pub fn is_write_skill(skill: &str) -> bool {
    matches!(
        skill,
        "generate_rfq"
            | "generate_rfp"
            | "rfq_create"
            | "rfq_respond"
            | "rfq_award"
            | "po_create"
            | "po_approve"
            | "po_send"
            | "po_cancel"
            | "supplier_create"
            | "create_supplier"
            | "create_po"
            | "cancel_po"
            | "award_rfq"
            | "contract_create"
            | "goods_receive"
            | "reserve_budget_commitment"
    )
}

/// Allowed argument keys for a skill (plus tenant_* always stripped at MCP layer).
fn allowed_keys(skill: &str) -> Option<&'static [&'static str]> {
    Some(match skill {
        "oc_coverage" => &[],
        "oc_tender_search" => &[
            "query",
            "country",
            "status",
            "category",
            "min_value",
            "days",
            "limit",
        ],
        "oc_recent" => &["country", "days", "limit"],
        "oc_process_history" => &["ocid"],
        "list-all-suppliers" | "list-all-contracts" | "list-all-invoices" => {
            &["limit", "offset", "cursor"]
        }
        "renewal-impact-analysis" => &["days_ahead", "limit"],
        "supplier-concentration-analysis" | "top-risk-suppliers" | "obligation-status-check" => {
            &["limit"]
        }
        "supplier-lookup" => &["supplier_id", "supplier_name", "name", "query"],
        "vendor-risk-analysis" => &["vendor_name", "supplier_name", "supplier_id", "name"],
        "contract-dependency-lookup" => &["contract_id", "id"],
        "search_policy" | "ask_compliance_question" => &["query", "limit"],
        "assess_supplier_risk" => &["supplier_id", "supplier_name", "name", "query"],
        "check_budget_availability" => &["budgetCode", "budget_code", "amount", "currency"],
        "generate_rfq" | "rfq_create" => &[
            "title",
            "query",
            "items",
            "supplier_ids",
            "deadline",
            "created_by",
        ],
        "spend_by_category" | "spend_analysis" => &["category", "period", "limit"],
        "scorecard" | "get_supplier" | "supplier_get" => &["supplier_id", "id"],
        "find_item_sources" => &["item_id", "required_qty", "sku", "query"],
        "list_suppliers" | "supplier_list" => &["limit", "offset"],
        "supplier_create" => &[
            "name",
            "category",
            "country",
            "payment_terms",
            "currency",
            "contact_email",
            "contact_phone",
        ],
        "create_supplier" => &["name", "category", "country", "lead_time_days", "actor"],
        _ => return None, // unknown → pass through filtered common keys only
    })
}

fn required_keys(skill: &str) -> &'static [&'static str] {
    match skill {
        "vendor-risk-analysis" => &["vendor_name"],
        "contract-dependency-lookup" => &["contract_id"],
        "oc_process_history" => &["ocid"],
        "supplier-lookup" => &["supplier_id"],
        "supplier_create" | "create_supplier" => &["name"],
        _ => &[],
    }
}

/// Build tool args from shared payload + optional per-item override.
/// Drops unknown keys when the skill has an allowlist; renames `days_ahead` → `days` for OCDS.
pub fn build_tool_args(skill: &str, shared: &Value, item: Option<&Value>) -> Result<Value, String> {
    let mut map = Map::new();
    if let Some(obj) = shared.as_object() {
        for (k, v) in obj {
            if k == "prior_hops" || k == "tenant_id" || k == "tenantId" || k == "tenant" {
                continue;
            }
            map.insert(k.clone(), v.clone());
        }
    }
    // Pipeworx: days_ahead → days
    if matches!(skill, "oc_tender_search" | "oc_recent") {
        if let Some(d) = map.remove("days_ahead") {
            map.entry("days".to_string()).or_insert(d);
        }
    }
    if let Some(item) = item {
        if let Some(obj) = item.as_object() {
            for (k, v) in obj {
                map.insert(k.clone(), v.clone());
            }
        }
    }
    // Lindle graph rows → Zavora create args (particular prior-hop items only).
    if matches!(skill, "supplier_create" | "create_supplier") {
        if !map.contains_key("name") {
            for alt in ["supplier_name", "vendor_name", "title"] {
                if let Some(v) = map.get(alt).cloned() {
                    map.insert("name".into(), v);
                    break;
                }
            }
        }
        if !map.contains_key("category") {
            if let Some(v) = map.get("industry").cloned() {
                map.insert("category".into(), v);
            } else {
                map.insert("category".into(), Value::String("general".into()));
            }
        }
        if !map.contains_key("country") {
            map.insert("country".into(), Value::String("XX".into()));
        }
        if skill == "supplier_create" && !map.contains_key("payment_terms") {
            map.insert("payment_terms".into(), Value::String("net30".into()));
        }
        if skill == "create_supplier" {
            map.entry("lead_time_days".to_string())
                .or_insert_with(|| Value::from(14));
            map.entry("actor".to_string())
                .or_insert_with(|| Value::String("lindle".into()));
        }
    }
    // Alias fills for required fields
    if skill == "vendor-risk-analysis" && !map.contains_key("vendor_name") {
        for alt in ["supplier_name", "name", "title"] {
            if let Some(v) = map.get(alt).cloned() {
                map.insert("vendor_name".into(), v);
                break;
            }
        }
    }
    if skill == "contract-dependency-lookup" && !map.contains_key("contract_id") {
        if let Some(v) = map.get("id").cloned() {
            map.insert("contract_id".into(), v);
        }
    }
    if skill == "supplier-lookup" && !map.contains_key("supplier_id") {
        for alt in ["id", "supplier_name", "name"] {
            if let Some(v) = map.get(alt).cloned() {
                map.insert("supplier_id".into(), v);
                break;
            }
        }
    }

    if let Some(allowed) = allowed_keys(skill) {
        map.retain(|k, _| allowed.iter().any(|a| a == k));
    } else {
        // Conservative filter for unknown skills
        const KEEP: &[&str] = &[
            "query",
            "limit",
            "offset",
            "cursor",
            "days",
            "days_ahead",
            "country",
            "status",
            "category",
            "amount",
            "title",
            "id",
            "supplier_id",
            "contract_id",
            "vendor_name",
            "ocid",
            "item_id",
            "sku",
        ];
        map.retain(|k, _| KEEP.iter().any(|a| a == k));
    }

    for req in required_keys(skill) {
        let ok = map
            .get(*req)
            .and_then(|v| v.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false)
            || map.get(*req).and_then(|v| v.as_i64()).is_some();
        if !ok {
            return Err(format!("skill `{skill}` missing required argument `{req}`"));
        }
    }
    Ok(Value::Object(map))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pipeworx_renames_days_and_drops_junk() {
        let shared = json!({"tenant_id":"acme","days_ahead":90,"query":"it","limit":5,"foo":1});
        let args = build_tool_args("oc_tender_search", &shared, None).unwrap();
        assert_eq!(args["days"], 90);
        assert_eq!(args["query"], "it");
        assert!(args.get("foo").is_none());
        assert!(args.get("tenant_id").is_none());
        assert!(args.get("days_ahead").is_none());
    }

    #[test]
    fn vendor_risk_requires_name() {
        let err = build_tool_args("vendor-risk-analysis", &json!({}), None).unwrap_err();
        assert!(err.contains("vendor_name"));
        let ok = build_tool_args(
            "vendor-risk-analysis",
            &json!({}),
            Some(&json!({"vendor_name": "Acme"})),
        )
        .unwrap();
        assert_eq!(ok["vendor_name"], "Acme");
    }

    #[test]
    fn write_skills_detected() {
        assert!(is_write_skill("rfq_create"));
        assert!(is_write_skill("generate_rfq"));
        assert!(!is_write_skill("list-all-suppliers"));
    }

    #[test]
    fn zavora_create_maps_lindle_item() {
        let item = json!({
            "supplier_id": "acme_onboard_s1",
            "supplier_name": "Rhein Metals KG",
            "country": "UR",
            "industry": "Manufacturing"
        });
        let proc = build_tool_args("supplier_create", &json!({}), Some(&item)).unwrap();
        assert_eq!(proc["name"], "Rhein Metals KG");
        assert_eq!(proc["category"], "Manufacturing");
        assert_eq!(proc["country"], "UR");
        assert_eq!(proc["payment_terms"], "net30");
        assert!(proc.get("supplier_id").is_none());
        assert!(proc.get("industry").is_none());

        let srm = build_tool_args("create_supplier", &json!({}), Some(&item)).unwrap();
        assert_eq!(srm["name"], "Rhein Metals KG");
        assert_eq!(srm["actor"], "lindle");
        assert_eq!(srm["lead_time_days"], 14);
    }
}
