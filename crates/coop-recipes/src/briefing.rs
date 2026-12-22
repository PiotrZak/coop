//! Fill sink-tool args from earlier Lindle hop rows.
//!
//! Briefing only writes keys the MCP tool schema accepts, and only when the
//! caller left them empty.
//!
//! - `query` ← supplier names
//! - `query` ← industry for item-source tools (`item_id` / `sku`)
//! - `country` ← most common country
//! - `supplier_name` ← first supplier name
//! - `category` ← industry, when the tool takes `category` and not `query`

use crate::mcp_payload::{extract_data_items, mcp_tool_payload};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

struct PriorFacts {
    query: Option<String>,
    supplier_name: Option<String>,
    country: Option<String>,
    industry: Option<String>,
}

fn nonempty_str(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn prior_items(prior: &[Value]) -> Vec<Value> {
    prior
        .iter()
        .filter_map(mcp_tool_payload)
        .flat_map(|payload| extract_data_items(&payload))
        .collect()
}

fn item_name(item: &Value) -> Option<String> {
    ["supplier_name", "vendor_name", "name"]
        .iter()
        .find_map(|k| item.get(*k).and_then(nonempty_str).map(str::to_string))
}

fn item_industry(item: &Value) -> Option<String> {
    ["industry", "category", "sector"]
        .iter()
        .find_map(|k| item.get(*k).and_then(nonempty_str).map(str::to_string))
}

fn item_country(item: &Value) -> Option<String> {
    let raw = item.get("country").and_then(nonempty_str)?;
    country_alias(raw).or_else(|| {
        if raw.eq_ignore_ascii_case("XX") {
            None
        } else if raw.len() == 2 && raw.chars().all(|ch| ch.is_ascii_alphabetic()) {
            Some(raw.to_ascii_uppercase())
        } else {
            Some(raw.to_string())
        }
    })
}

fn country_alias(raw: &str) -> Option<String> {
    let key = raw.trim();
    let mapped = match key.to_ascii_uppercase().as_str() {
        "UR" | "UY" => "Uruguay",
        "IT" => "Italy",
        "PL" => "Poland",
        "US" | "USA" => "United States",
        "DE" => "Germany",
        "HR" => "Croatia",
        "AR" => "Argentina",
        "MX" => "Mexico",
        "PE" => "Peru",
        "KE" => "Kenya",
        "GH" => "Ghana",
        "NG" => "Nigeria",
        "ZM" => "Zambia",
        "RW" => "Rwanda",
        "TZ" => "Tanzania",
        "TH" => "Thailand",
        "AL" => "Albania",
        "XK" => "Kosovo",
        "LR" => "Liberia",
        "GT" => "Guatemala",
        "HN" => "Honduras",
        "DO" => "Dominican Republic",
        _ => return None,
    };
    Some(mapped.into())
}

fn unique_take(values: impl Iterator<Item = String>, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        if out.iter().any(|seen| seen == &value) {
            continue;
        }
        out.push(value);
        if out.len() == max {
            break;
        }
    }
    out
}

fn query_from_items(items: &[Value]) -> Option<String> {
    let names = unique_take(items.iter().filter_map(item_name), 3);
    if names.is_empty() {
        None
    } else {
        Some(names.join(" "))
    }
}

fn country_from_items(items: &[Value]) -> Option<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for item in items {
        if let Some(country) = item_country(item) {
            *counts.entry(country).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(country, _)| country)
}

impl PriorFacts {
    fn from_prior(prior: &[Value]) -> Self {
        let items = prior_items(prior);
        Self {
            query: query_from_items(&items),
            supplier_name: items.iter().find_map(item_name),
            country: country_from_items(&items),
            industry: items.iter().find_map(item_industry),
        }
    }
}

/// Supplier names from earlier hops, joined for a fallback `query`.
pub fn tender_query_from_prior(prior: &[Value]) -> Option<String> {
    query_from_items(&prior_items(prior))
}

pub fn dominant_country_from_prior(prior: &[Value]) -> Option<String> {
    country_from_items(&prior_items(prior))
}

pub fn industry_from_prior(prior: &[Value]) -> Option<String> {
    PriorFacts::from_prior(prior).industry
}

fn coverage_countries(prior: &[Value]) -> Vec<String> {
    prior
        .iter()
        .filter_map(mcp_tool_payload)
        .flat_map(|payload| {
            payload
                .get("sources")
                .or_else(|| payload.pointer("/structuredContent/sources"))
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|row| {
            row.get("country")
                .and_then(nonempty_str)
                .map(str::to_string)
        })
        .collect()
}

/// Map a supplier country onto an `oc_coverage` country name when possible.
pub fn covered_country_name(country: &str, prior: &[Value]) -> Option<String> {
    let covered = coverage_countries(prior);
    let candidates = [
        Some(country.trim().to_string()),
        country_alias(country),
        item_country(&json!({"country": country})),
    ];
    if covered.is_empty() {
        return candidates.into_iter().flatten().find(|s| !s.is_empty());
    }
    for candidate in candidates.into_iter().flatten() {
        if let Some(hit) = covered
            .iter()
            .find(|name| name.eq_ignore_ascii_case(&candidate))
        {
            return Some(hit.clone());
        }
    }
    None
}

pub fn country_for_supplier(name: &str, prior: &[Value]) -> Option<String> {
    prior_items(prior).into_iter().find_map(|item| {
        let item_name = item_name(&item)?;
        if item_name.eq_ignore_ascii_case(name) {
            item_country(&item)
        } else {
            None
        }
    })
}

pub fn industry_for_supplier(name: &str, prior: &[Value]) -> Option<String> {
    prior_items(prior).into_iter().find_map(|item| {
        let item_name = item_name(&item)?;
        if item_name.eq_ignore_ascii_case(name) {
            item_industry(&item)
        } else {
            None
        }
    })
}

/// Drop a trailing legal form so `Decathlon Sp. z o.o.` can search as `Decathlon`.
pub fn short_supplier_query(name: &str) -> Option<String> {
    const SUFFIXES: &[&str] = &[
        " sp. z o.o.",
        " sp. z o. o.",
        " s.r.l.",
        " srl",
        " gmbh",
        " llc",
        " ltd",
        " limited",
        " ag",
        " sa",
        " sas",
        " bv",
        " plc",
        " inc",
        " inc.",
        " co.",
    ];
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    for suffix in SUFFIXES {
        if lower.ends_with(suffix) {
            let short = trimmed[..trimmed.len() - suffix.len()].trim();
            if short.len() >= 3 {
                return Some(short.to_string());
            }
        }
    }
    None
}

fn item_field(item: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| item.get(*k).and_then(nonempty_str).map(str::to_string))
}

/// Industry/category for a fallback search after a supplier-name miss.
pub fn industry_fallback_query(
    item: Option<&Value>,
    prior: &[Value],
    current_query: Option<&str>,
) -> Option<String> {
    let industry = item
        .and_then(|row| item_field(row, &["industry", "category", "sector"]))
        .or_else(|| industry_from_prior(prior))?;
    if current_query.is_some_and(|q| q.eq_ignore_ascii_case(&industry)) {
        None
    } else {
        Some(industry)
    }
}

fn has_nonempty(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).and_then(nonempty_str).is_some()
}

fn accepts(keys: &[String], key: &str) -> bool {
    keys.iter().any(|k| k == key)
}

fn fill_empty(map: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    if has_nonempty(map, key) {
        return;
    }
    if let Some(value) = value {
        map.insert(key.into(), json!(value));
    }
}

fn item_source_tool(keys: &[String]) -> bool {
    accepts(keys, "item_id") || accepts(keys, "sku")
}

fn spend_category_tool(keys: &[String]) -> bool {
    accepts(keys, "category") && !accepts(keys, "query")
}

/// Fill sink-tool args from prior Lindle results when the caller did not set them.
pub fn apply_prior_briefing(keys: &[String], args: &mut Value, prior: &[Value]) {
    if prior.is_empty() || keys.is_empty() {
        return;
    }
    let Some(map) = args.as_object_mut() else {
        return;
    };

    let already_scoped = has_nonempty(map, "category") || has_nonempty(map, "query");
    if already_scoped && (item_source_tool(keys) || spend_category_tool(keys)) {
        return;
    }

    let facts = PriorFacts::from_prior(prior);
    if accepts(keys, "query") {
        let query = if item_source_tool(keys) {
            facts.industry.as_deref()
        } else {
            facts.query.as_deref()
        };
        fill_empty(map, "query", query);
    }
    if accepts(keys, "country") {
        fill_empty(map, "country", facts.country.as_deref());
    }
    if accepts(keys, "supplier_name") {
        fill_empty(map, "supplier_name", facts.supplier_name.as_deref());
    }
    if spend_category_tool(keys) {
        fill_empty(map, "category", facts.industry.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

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
        assert_eq!(
            dominant_country_from_prior(&prior).as_deref(),
            Some("Germany")
        );
        assert_eq!(
            PriorFacts::from_prior(&prior).supplier_name.as_deref(),
            Some("EuroSeal Parts")
        );
    }

    #[test]
    fn query_does_not_fall_back_to_industry() {
        let prior = vec![hop(
            "1.signal.risk",
            json!([{"industry":"Manufacturing","country":"DE"}]),
        )];
        assert_eq!(tender_query_from_prior(&prior), None);
        let mut args = json!({});
        apply_prior_briefing(
            &keys(&["query", "country", "status", "category", "days", "limit"]),
            &mut args,
            &prior,
        );
        assert!(args.get("query").is_none());
        assert_eq!(args["country"], "Germany");
    }

    #[test]
    fn oc_tender_gets_supplier_query_and_country() {
        let prior = vec![hop(
            "1.signal.risk",
            json!([{"supplier_name":"Acme Components GmbH","country":"UR"}]),
        )];
        let mut args = json!({"limit": 5});
        apply_prior_briefing(
            &keys(&["query", "country", "status", "category", "days", "limit"]),
            &mut args,
            &prior,
        );
        assert_eq!(args["query"], "Acme Components GmbH");
        assert_eq!(args["country"], "Uruguay");
        assert_eq!(
            dominant_country_from_prior(&prior).as_deref(),
            Some("Uruguay")
        );
        assert_eq!(
            industry_fallback_query(
                Some(&json!({"industry":"Manufacturing"})),
                &prior,
                Some("Acme Components GmbH"),
            )
            .as_deref(),
            Some("Manufacturing")
        );
        assert_eq!(
            short_supplier_query("Decathlon Sp. z o.o.").as_deref(),
            Some("Decathlon")
        );
    }

    #[test]
    fn maps_country_onto_coverage_name() {
        let prior = vec![json!({
            "id": "2.market.coverage",
            "status": "ok",
            "result": {"artifact": {"data": {"structuredContent": {
                "sources": [{"country":"Uruguay"},{"country":"Italy"}]
            }}}}
        })];
        assert_eq!(
            covered_country_name("UR", &prior).as_deref(),
            Some("Uruguay")
        );
        assert_eq!(covered_country_name("Poland", &prior), None);
    }

    #[test]
    fn does_not_override_explicit_query() {
        let prior = vec![hop("1.signal.risk", json!([{"name":"Other"}]))];
        let mut args = json!({"query": "steel bearings"});
        apply_prior_briefing(
            &keys(&["query", "country", "status", "category", "days", "limit"]),
            &mut args,
            &prior,
        );
        assert_eq!(args["query"], "steel bearings");
    }

    #[test]
    fn assess_risk_uses_full_supplier_name() {
        let prior = vec![hop(
            "2.top_risk",
            json!([{"supplier_name":"Acme Components GmbH"}]),
        )];
        let mut args = json!({});
        apply_prior_briefing(
            &keys(&["supplier_id", "supplier_name", "name", "query"]),
            &mut args,
            &prior,
        );
        assert_eq!(args["supplier_name"], "Acme Components GmbH");
        assert_eq!(args["query"], "Acme Components GmbH");
    }

    #[test]
    fn spend_fills_category_from_industry() {
        let prior = vec![hop(
            "1.suppliers",
            json!([{"supplier_name":"Acme","industry":"Manufacturing"}]),
        )];
        let mut args = json!({});
        apply_prior_briefing(&keys(&["category", "period", "limit"]), &mut args, &prior);
        assert_eq!(args["category"], "Manufacturing");
    }

    #[test]
    fn spend_keeps_explicit_query() {
        let prior = vec![hop("1.suppliers", json!([{"industry":"Manufacturing"}]))];
        let mut args = json!({"query": "steel"});
        apply_prior_briefing(&keys(&["category", "period", "limit"]), &mut args, &prior);
        assert!(args.get("category").is_none());
        assert_eq!(args["query"], "steel");
    }

    #[test]
    fn item_sources_query_from_industry() {
        let prior = vec![hop(
            "1.suppliers",
            json!([{"supplier_name":"Acme","industry":"Manufacturing"}]),
        )];
        let mut args = json!({});
        apply_prior_briefing(
            &keys(&["item_id", "required_qty", "sku", "query"]),
            &mut args,
            &prior,
        );
        assert_eq!(args["query"], "Manufacturing");
    }

    #[test]
    fn missing_schema_is_not_briefed() {
        let prior = vec![hop("1.suppliers", json!([{"name":"Acme","country":"DE"}]))];
        let mut args = json!({});
        apply_prior_briefing(&[], &mut args, &prior);
        assert_eq!(args, json!({}));
    }
}
