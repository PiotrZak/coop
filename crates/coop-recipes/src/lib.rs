//! Shared workflow hop recipes — journey *what* (not *when*).
//!
//! Structured with workflow-agnostic DDD + SOLID layers so any domain
//! (procurement, finance, compliance, custom JSON workflows) plugs in cleanly:
//! - [`domain`] — value objects, invariants, and object-safe ports (`RecipeCatalog`, `CountryResolver`, `PayloadExtractor`, `PayloadClassifier`)
//! - [`application`] — `StaticCatalog`, `DynamicCatalog`, `CompositeCatalog`, `SequenceResolver`, `BriefingEngine`
//! - [`infrastructure`] — MCP envelope extraction/classification & data-driven reference tables
//! - [`procurement`] — built-in procurement recipe catalog & rules
//!
//! Root-level helpers keep default-wired procurement/MCP ergonomics for `coop-temporal` and `coop-a2a`.
//!
//! Source of truth: [WORKFLOWS.md](../../docs/WORKFLOWS.md).

use anyhow::Result;
use serde_json::Value;

pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod procurement;

pub use application::{
    parse_hops, BriefingEngine, BriefingRules, CompositeCatalog, DynamicCatalog, SequenceResolver,
    StaticCatalog,
};
pub use domain::{
    build_tool_args_with_rules, derive_run_state, quality_report, summarize_hops, ArgRules,
    CountryResolver, FieldAliasRule, FieldRename, ForeachSpec, HopQuality, HopStatus,
    NameNormalizer, PayloadClassifier, PayloadExtractor, QualityCounts, RecipeCatalog,
    RecipeDefinition, RecipeMeta, RecipeSpec, ResolvedSequence, RunState, SequenceHop, ToolSchema,
    FOREACH_CAP,
};
pub use infrastructure::{
    classify_payload, extract_data_items, hop_is_error, hops_summary_json, item_arg_value,
    item_arg_value_with_aliases, mcp_tool_payload, search_result_empty, tenant_from_data,
    McpPayloadClassifier, McpPayloadExtractor, SuffixNameNormalizer, TableCountryResolver,
};
pub use procurement::{
    capability_journey, contract_pipeline_close, contract_pipeline_draft,
    contract_pipeline_negotiate, events, mcp_lindle_pull_core, mcp_lindle_signal_core,
    mcp_pull_push, risk_renewal_market_scan, tenant_concentration, tenant_obligation_audit,
    tenant_renewal_watch, tenant_supplier_risk, PROCUREMENT_RECIPES,
};

fn default_catalog() -> StaticCatalog<'static> {
    procurement::catalog()
}

fn default_briefing() -> BriefingEngine<'static, McpPayloadExtractor, TableCountryResolver<'static>>
{
    static EXTRACTOR: McpPayloadExtractor = McpPayloadExtractor;
    static COUNTRIES: TableCountryResolver<'static> =
        TableCountryResolver::new(infrastructure::DEFAULT_COUNTRIES);
    BriefingEngine::with_rules(&EXTRACTOR, &COUNTRIES, procurement::rules::briefing_rules())
}

// ── Default-wired facade functions (procurement backward compatibility) ──────

pub fn stage_for(event: &str) -> Option<Vec<SequenceHop>> {
    default_catalog().stage_for(event)
}

pub fn next_event(event: &str) -> Option<String> {
    default_catalog().next_event(event)
}

pub fn domain_of(event: &str) -> Option<String> {
    default_catalog().domain_of(event)
}

pub fn category_of(event: &str) -> Option<String> {
    default_catalog().category_of(event)
}

pub fn event_names() -> &'static [&'static str] {
    events::all()
}

pub fn resolve_sequence(payload: &Value) -> Result<ResolvedSequence> {
    let catalog = default_catalog();
    SequenceResolver::new(&catalog).resolve(payload)
}

pub fn build_tool_args(
    schema: Option<&ToolSchema>,
    shared: &Value,
    item: Option<&Value>,
) -> Result<Value, String> {
    build_tool_args_with_rules(schema, shared, item, &procurement::rules::arg_rules())
}

pub fn apply_prior_briefing(keys: &[String], args: &mut Value, prior: &[Value]) {
    default_briefing().apply(keys, args, prior);
}

pub fn tender_query_from_prior(prior: &[Value]) -> Option<String> {
    default_briefing().join_names_from_prior(prior)
}

pub fn dominant_country_from_prior(prior: &[Value]) -> Option<String> {
    default_briefing().dominant_country_from_prior(prior)
}

pub fn industry_from_prior(prior: &[Value]) -> Option<String> {
    default_briefing().primary_category_from_prior(prior)
}

pub fn covered_country_name(country: &str, prior: &[Value]) -> Option<String> {
    default_briefing().covered_country_name(country, prior)
}

pub fn country_for_supplier(name: &str, prior: &[Value]) -> Option<String> {
    default_briefing().country_for_entity(name, prior)
}

pub fn industry_for_supplier(name: &str, prior: &[Value]) -> Option<String> {
    default_briefing().category_for_entity(name, prior)
}

pub fn industry_fallback_query(
    item: Option<&Value>,
    prior: &[Value],
    current_query: Option<&str>,
) -> Option<String> {
    default_briefing().fallback_category_query(item, prior, current_query)
}

pub fn short_supplier_query(name: &str) -> Option<String> {
    SuffixNameNormalizer::default().short_name(name)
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
    fn capability_matches_hop_table() {
        let h = stage_for(events::CAPABILITY_JOURNEY).unwrap();
        assert_eq!(h[0].id, "1.signal.suppliers");
        assert_eq!(h[0].target_agent, "mcp-lindle");
        assert_eq!(h[4].id, "3.market.tenders");
        assert!(h[4].foreach.is_some());
        assert_eq!(h[4].target_agent, "pipeworx");
        assert_eq!(h[5].id, "1.discover");
        assert_eq!(h[5].target_agent, "exa");
        assert_eq!(h[5].skill, "web_search_exa");
        assert!(!h[5].write, "web search is read-only");
        assert_eq!(h.last().unwrap().id, "6.audit.runs");
    }

    #[test]
    fn mcp_pull_push_signal_then_foreach_ocds() {
        let h = mcp_pull_push();
        assert_eq!(h.len(), 5);
        assert_eq!(h[0].skill, "list-all-suppliers");
        assert_eq!(h[1].skill, "top-risk-suppliers");
        assert_eq!(h[3].skill, "oc_coverage");
        assert!(h[4].foreach.is_some());
        assert_eq!(h[4].skill, "oc_tender_search");
        assert!(h.iter().all(|x| !x.human_gate));
    }

    #[test]
    fn risk_renewal_market_scan_hops() {
        let h = stage_for(events::RISK_RENEWAL_MARKET_SCAN).unwrap();
        assert_eq!(h.len(), 5);
        assert_eq!(h[0].target_agent, "mcp-lindle");
        assert_eq!(h[0].skill, "list-all-suppliers");
        assert_eq!(h[1].skill, "top-risk-suppliers");
        assert_eq!(h[2].skill, "renewal-impact-analysis");
        assert_eq!(h[3].target_agent, "pipeworx");
        assert_eq!(h[3].skill, "oc_coverage");
        assert!(h[4].foreach.is_some());
        assert_eq!(h[4].skill, "oc_tender_search");
    }

    #[test]
    fn tenant_scenarios_span_multiple_mcps() {
        let r = stage_for(events::TENANT_RENEWAL_WATCH).unwrap();
        assert_eq!(r[0].target_agent, "mcp-lindle");
        assert!(r[4].foreach.is_some());
        assert_eq!(r[4].target_agent, "pipeworx");
        assert_eq!(r[6].target_agent, "mcp-enterprise-proc");
        assert_eq!(r[8].target_agent, "mcp-zavora-proc");

        let risk = stage_for(events::TENANT_SUPPLIER_RISK).unwrap();
        assert!(risk[2].foreach.is_some());
        assert_eq!(risk[3].target_agent, "mcp-enterprise-proc");
        assert_eq!(risk[5].target_agent, "mcp-zavora-supplier");
        assert!(risk[7].foreach.is_some());
        assert_eq!(risk[7].target_agent, "pipeworx");

        let conc = stage_for(events::TENANT_CONCENTRATION).unwrap();
        assert!(conc[4].foreach.is_some());
        assert_eq!(conc[4].skill, "oc_tender_search");
        assert_eq!(conc[7].target_agent, "mcp-zavora-proc");
        assert_eq!(conc[8].target_agent, "mcp-zavora-supplier");

        let audit = stage_for(events::TENANT_OBLIGATION_AUDIT).unwrap();
        assert!(audit[3].foreach.is_some());
        assert_eq!(audit[4].target_agent, "mcp-enterprise-proc");
        assert_eq!(audit[7].target_agent, "mcp-zavora-supplier");
        let agents: std::collections::HashSet<_> =
            audit.iter().map(|h| h.target_agent.as_str()).collect();
        assert!(agents.contains("mcp-lindle"));
        assert!(agents.len() >= 3);
    }

    #[test]
    fn draft_matches_pipeline_and_next() {
        let h = stage_for(events::CONTRACT_PIPELINE_DRAFT).unwrap();
        assert_eq!(h.len(), 4);
        assert!(h[3].human_gate);
        assert_eq!(h[3].skill, "human.review_drafts");
        assert_eq!(
            next_event(events::CONTRACT_PIPELINE_DRAFT).as_deref(),
            Some(events::CONTRACT_PIPELINE_NEGOTIATE)
        );
    }

    #[test]
    fn resolve_on_pipeline_draft_carries_domain_and_category() {
        let r = resolve_sequence(&json!({"on": "contract.pipeline.draft"})).unwrap();
        assert_eq!(r.on.as_deref(), Some("contract.pipeline.draft"));
        assert_eq!(r.domain.as_deref(), Some("procurement"));
        assert_eq!(r.category.as_deref(), Some("contract_pipeline"));
        assert_eq!(r.next.as_deref(), Some(events::CONTRACT_PIPELINE_NEGOTIATE));
    }

    #[test]
    fn resolve_inject() {
        let r = resolve_sequence(&json!({
            "on": "contract.pipeline.negotiate",
            "sequence": [{"id":"x","target_agent":"mas","skill":"vote"}]
        }))
        .unwrap();
        assert_eq!(r.hops.len(), 4);
        assert_eq!(r.hops.last().unwrap().skill, "vote");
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

    #[test]
    fn procurement_arg_rules_rename_days_ahead() {
        let s = ToolSchema {
            properties: vec!["days".into(), "query".into()],
            required: vec![],
            write: false,
        };
        let args = build_tool_args(
            Some(&s),
            &json!({"tenant_id": "acme", "days_ahead": 90, "query": "it", "extra": 1}),
            None,
        )
        .unwrap();
        assert_eq!(args["days"], 90);
        assert!(args.get("tenant_id").is_none());
        assert!(args.get("extra").is_none());
    }

    #[test]
    fn dynamic_and_composite_catalogs_support_new_workflows() {
        let custom = DynamicCatalog::from_json(&json!([
            {
                "event": "compliance.kyc.check",
                "aliases": ["kyc"],
                "domain": "compliance",
                "category": "onboarding",
                "next_event": "compliance.kyc.review",
                "hops": [
                    {"id": "1.screen", "target_agent": "kyc-svc", "skill": "sanctions.screen"},
                    {"id": "2.gate", "target_agent": "human", "skill": "compliance.approve", "human_gate": true}
                ]
            }
        ]))
        .unwrap();

        let proc_cat = procurement::catalog();
        let composite = CompositeCatalog::new(vec![&proc_cat, &custom]);
        let resolver = SequenceResolver::new(&composite);

        let kyc = resolver.resolve(&json!({"on": "kyc"})).unwrap();
        assert_eq!(kyc.domain.as_deref(), Some("compliance"));
        assert_eq!(kyc.category.as_deref(), Some("onboarding"));
        assert_eq!(kyc.next.as_deref(), Some("compliance.kyc.review"));
        assert_eq!(kyc.hops.len(), 2);
        assert!(kyc.hops[1].human_gate);

        let proc_seq = resolver
            .resolve(&json!({"on": events::TENANT_RENEWAL_WATCH}))
            .unwrap();
        assert_eq!(proc_seq.domain.as_deref(), Some("procurement"));
        assert_eq!(composite.by_domain("compliance").len(), 1);
        assert_eq!(composite.by_domain("procurement").len(), 9);
    }
}
