//! Turn prior Lindle hop payloads into args for sink MCPs (Pipeworx, enterprise).
//!
//! Without this, `oc_tender_search` ignores tenant graph results and uses a shared
//! default `query` — so Lindle → Pipeworx looks connected but is not.

use crate::mcp_payload::{extract_data_items, mcp_tool_payload};
use serde_json::{json, Map, Value};

fn nonempty_str(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn hop_by_id<'a>(prior: &'a [Value], id: &str) -> Option<&'a Value> {
    prior
        .iter()
        .find(|h| h.get("id").and_then(|v| v.as_str()) == Some(id))
}

fn items_from_hop(prior: &[Value], hop_id: &str) -> Vec<Value> {
    hop_by_id(prior, hop_id)
        .and_then(mcp_tool_payload)
        .map(|p| extract_data_items(&p))
        .unwrap_or_default()
}

fn item_name(item: &Value) -> Option<String> {
    ["supplier_name", "vendor_name", "name", "title"]
        .iter()
        .find_map(|k| item.get(*k).and_then(nonempty_str).map(str::to_string))
}

fn item_industry(item: &Value) -> Option<String> {
    ["industry", "category", "sector"]
        .iter()
        .find_map(|k| item.get(*k).and_then(nonempty_str).map(str::to_string))
}

fn item_country(item: &Value) -> Option<String> {
    item.get("country")
        .and_then(nonempty_str)
        .map(|c| c.to_ascii_uppercase())
        // Skip demo placeholders that are not ISO markets Pipeworx indexes.
        .filter(|c| c.len() == 2 && c.chars().all(|ch| ch.is_ascii_alphabetic()) && c != "UR" && c != "XX")
}

/// Prefer risk / renewal / supplier hops; build a short free-text OCDS query.
pub fn tender_query_from_prior(prior: &[Value]) -> Option<String> {
    const PREFERRED: &[&str] = &[
        "1.signal.risk",
        "0.pull.risk",
        "2.top_risk",
        "1.signal.renewals",
        "0.pull.renewals",
        "1.renewals",
        "0.pull.suppliers",
        "1.suppliers",
    ];
    for id in PREFERRED {
        let items = items_from_hop(prior, id);
        let mut parts: Vec<String> = items.iter().filter_map(item_name).take(3).collect();
        if parts.is_empty() {
            parts = items.iter().filter_map(item_industry).take(3).collect();
        }
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    // Fall back: scan any prior hop with named rows.
    for hop in prior {
        let Some(id) = hop.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if PREFERRED.contains(&id) {
            continue;
        }
        let items = items_from_hop(prior, id);
        let parts: Vec<String> = items.iter().filter_map(item_name).take(3).collect();
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    None
}

pub fn dominant_country_from_prior(prior: &[Value]) -> Option<String> {
    let mut counts: Map<String, Value> = Map::new();
    for hop in prior {
        let Some(payload) = mcp_tool_payload(hop) else {
            continue;
        };
        for item in extract_data_items(&payload) {
            if let Some(c) = item_country(&item) {
                let n = counts.get(&c).and_then(|v| v.as_u64()).unwrap_or(0) + 1;
                counts.insert(c, json!(n));
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| n.as_u64().unwrap_or(0))
        .map(|(c, _)| c)
}

fn has_nonempty(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key)
        .and_then(nonempty_str)
        .is_some()
}

/// Fill sink-tool args from prior Lindle results when the caller did not set them.
pub fn apply_prior_briefing(skill: &str, args: &mut Value, prior: &[Value]) {
    if prior.is_empty() {
        return;
    }
    let Some(map) = args.as_object_mut() else {
        return;
    };
    match skill {
        "oc_tender_search" => {
            if !has_nonempty(map, "query") {
                if let Some(q) = tender_query_from_prior(prior) {
                    map.insert("query".into(), json!(q));
                }
            }
            if !has_nonempty(map, "country") {
                if let Some(c) = dominant_country_from_prior(prior) {
                    map.insert("country".into(), json!(c));
                }
            }
        }
        "search_policy" | "ask_compliance_question" | "assess_supplier_risk" => {
            if !has_nonempty(map, "query") {
                if let Some(q) = tender_query_from_prior(prior) {
                    map.insert("query".into(), json!(q));
                }
            }
            if skill == "assess_supplier_risk" && !has_nonempty(map, "supplier_name") {
                if let Some(q) = tender_query_from_prior(prior) {
                    // First token ≈ first supplier name when briefing is "Name1 Name2".
                    let first = q.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
                    if !first.is_empty() {
                        map.insert("supplier_name".into(), json!(first));
                    }
                }
            }
        }
        "spend_by_category" | "spend_analysis" | "find_item_sources" => {
            if !has_nonempty(map, "category") && !has_nonempty(map, "query") {
                // Prefer industry from supplier rows.
                for id in ["0.pull.suppliers", "1.suppliers", "1.signal.risk", "0.pull.risk"] {
                    if let Some(ind) = items_from_hop(prior, id)
                        .iter()
                        .find_map(item_industry)
                    {
                        if skill == "find_item_sources" {
                            map.insert("query".into(), json!(ind));
                        } else {
                            map.insert("category".into(), json!(ind));
                        }
                        break;
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hop(id: &str, rows: Value) -> Value {
        json!({
            "id": id,
            "status": "ok",
            "result": {
                "artifact": {
                    "data": {
                        "content": [{"type":"text","text": serde_json::to_string(&json!({"tool":"x","data": rows})).unwrap()}]
                    }
                }
            }
        })
    }

    #[test]
    fn query_from_risk_names() {
        let prior = vec![hop(
            "1.signal.risk",
            json!([
                {"name":"EuroSeal Parts","country":"DE","industry":"Manufacturing"},
                {"name":"Maverick MRO LLC","country":"DE"}
            ]),
        )];
        assert_eq!(
            tender_query_from_prior(&prior).as_deref(),
            Some("EuroSeal Parts Maverick MRO LLC")
        );
        assert_eq!(dominant_country_from_prior(&prior).as_deref(), Some("DE"));
    }

    #[test]
    fn oc_tender_gets_briefing() {
        let prior = vec![hop(
            "0.pull.risk",
            json!([{"supplier_name":"Acme Components GmbH","country":"PL"}]),
        )];
        let mut args = json!({"limit": 5});
        apply_prior_briefing("oc_tender_search", &mut args, &prior);
        assert_eq!(args["query"], "Acme Components GmbH");
        assert_eq!(args["country"], "PL");
    }

    #[test]
    fn does_not_override_explicit_query() {
        let prior = vec![hop("1.signal.risk", json!([{"name":"Other"}]))];
        let mut args = json!({"query": "steel bearings"});
        apply_prior_briefing("oc_tender_search", &mut args, &prior);
        assert_eq!(args["query"], "steel bearings");
    }
}
