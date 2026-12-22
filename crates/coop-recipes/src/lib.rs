//! Shared hop recipes — journey *what* (not *when*).
//!
//! Used by Process (`coop-temporal`) and the demo in-hub sequencer (`coop-a2a`).
//! Source of truth: [TODO_PROCUREMENT.md](../../docs/TODO_PROCUREMENT.md).
//!
//! 1. **Capability journey** (`capability.journey`)
//! 2. **Contract pipeline** (`contract.pipeline.draft` → `.negotiate` → `.close`)
//!
//! Opaque commands only — no RFQ/contract aggregates.
//!
//! ```text
//! on capability.journey          → full capability hop table
//! on risk.renewal.market_scan    → Risk & renewal market scan
//! on tenant.renewal_watch        → Lindle renewals → OCDS + policy RFQ + Zavora RFQ
//! on tenant.supplier_risk        → Lindle risk → enterprise + SRM scorecard + OCDS
//! on tenant.concentration        → Lindle concentration → OCDS + spend sinks
//! on tenant.obligation_audit     → Lindle audit → policy + Zavora spend check
//! on contract.pipeline.draft     → request → draft → dpa → «review_drafts»
//! on contract.pipeline.negotiate → negotiate → «approve_terms»
//! on contract.pipeline.close     → votes → «legal» → «signature»
//! ```
//!
//! `{ "on": "contract.pipeline.draft", "data": {…} }`
//! inject: `{ "on": "…", "sequence": [ … ] }`
//! Tenant scenarios need `data.tenant_id` (Lindle) on every hop.

use anyhow::{bail, Result};
use serde_json::Value;

pub mod briefing;
pub mod mcp_payload;
pub mod sequence_outcome;
pub mod skill_meta;

pub use briefing::{
    apply_prior_briefing, country_for_supplier, covered_country_name, dominant_country_from_prior,
    industry_fallback_query, industry_for_supplier, industry_from_prior, short_supplier_query,
};
pub use mcp_payload::{
    classify_payload, extract_data_items, hop_is_error, item_arg_value, mcp_tool_payload,
    search_result_empty, tenant_from_data, FOREACH_CAP,
};
pub use sequence_outcome::{
    derive_run_state, hops_summary_json, quality_report, summarize_hops, HopQuality, HopStatus,
    RunState,
};
pub use skill_meta::{build_tool_args, ToolSchema};

/// Domain events that open a documented journey stage.
pub mod events {
    /// Capability journey (first signals / pilot hops).
    pub const CAPABILITY_JOURNEY: &str = "capability.journey";
    /// Risk & renewal market scan: Lindle signals → Pipeworx tenders per risky supplier.
    pub const RISK_RENEWAL_MARKET_SCAN: &str = "risk.renewal.market_scan";
    /// Renewals → market alternatives → policy RFQ / budget → sandbox RFQ.
    pub const TENANT_RENEWAL_WATCH: &str = "tenant.renewal_watch";
    /// Tenant risk → enterprise risk/policy → SRM scorecard → OCDS tenders.
    pub const TENANT_SUPPLIER_RISK: &str = "tenant.supplier_risk";
    /// Concentration → OCDS coverage/search → enterprise + Zavora spend.
    pub const TENANT_CONCENTRATION: &str = "tenant.concentration";
    /// Contract/invoice/obligation audit → policy search → Zavora spend.
    pub const TENANT_OBLIGATION_AUDIT: &str = "tenant.obligation_audit";
    /// Contract pipeline — MSA/DPA drafts + human review.
    pub const CONTRACT_PIPELINE_DRAFT: &str = "contract.pipeline.draft";
    /// Contract pipeline — negotiate after drafts approved.
    pub const CONTRACT_PIPELINE_NEGOTIATE: &str = "contract.pipeline.negotiate";
    /// Contract pipeline — risk/compliance votes + legal/signature gates.
    pub const CONTRACT_PIPELINE_CLOSE: &str = "contract.pipeline.close";

    pub fn all() -> &'static [&'static str] {
        &[
            CAPABILITY_JOURNEY,
            RISK_RENEWAL_MARKET_SCAN,
            TENANT_RENEWAL_WATCH,
            TENANT_SUPPLIER_RISK,
            TENANT_CONCENTRATION,
            TENANT_OBLIGATION_AUDIT,
            CONTRACT_PIPELINE_DRAFT,
            CONTRACT_PIPELINE_NEGOTIATE,
            CONTRACT_PIPELINE_CLOSE,
        ]
    }
}

/// Fan-out: run once per item from a prior hop's `data[]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeachSpec {
    /// Prior hop id (e.g. `1.contracts`).
    pub prior_hop: String,
    /// Arg name to set on each call (e.g. `contract_id`, `vendor_name`).
    pub item_arg: String,
    /// Field on each item (default: `id`, or same as `item_arg` semantics via [`item_arg_value`]).
    pub item_field: String,
    /// Max items (capped by [`FOREACH_CAP`]).
    pub max: usize,
}

/// Opaque command dispatched to a sibling adapter (or human gate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceHop {
    pub id: String,
    pub target_agent: String,
    pub skill: String,
    pub human_gate: bool,
    /// When set, expand into up to `max` child calls.
    pub foreach: Option<ForeachSpec>,
    /// Write tag from the recipe, or later from MCP tool annotations.
    pub write: bool,
}

impl SequenceHop {
    fn cmd(id: &str, target_agent: &str, skill: &str) -> Self {
        Self {
            id: id.into(),
            target_agent: target_agent.into(),
            skill: skill.into(),
            human_gate: false,
            foreach: None,
            write: false,
        }
    }

    fn write_cmd(id: &str, target_agent: &str, skill: &str) -> Self {
        let mut hop = Self::cmd(id, target_agent, skill);
        hop.write = true;
        hop
    }

    fn foreach(
        id: &str,
        target_agent: &str,
        skill: &str,
        prior_hop: &str,
        item_arg: &str,
        item_field: &str,
    ) -> Self {
        Self {
            id: id.into(),
            target_agent: target_agent.into(),
            skill: skill.into(),
            human_gate: false,
            foreach: Some(ForeachSpec {
                prior_hop: prior_hop.into(),
                item_arg: item_arg.into(),
                item_field: item_field.into(),
                max: FOREACH_CAP,
            }),
            write: false,
        }
    }

    fn gate(id: &str, skill: &str) -> Self {
        Self {
            id: id.into(),
            target_agent: "human".into(),
            skill: skill.into(),
            human_gate: true,
            foreach: None,
            write: false,
        }
    }
}

/// Stage opened by `on` / `event`.
pub fn stage_for(event: &str) -> Option<Vec<SequenceHop>> {
    match normalize(event).as_str() {
        e if e == events::CAPABILITY_JOURNEY => Some(capability_journey()),
        e if e == events::RISK_RENEWAL_MARKET_SCAN || e == "capability.journey.basic" => {
            Some(risk_renewal_market_scan())
        }
        e if e == events::TENANT_RENEWAL_WATCH => Some(tenant_renewal_watch()),
        e if e == events::TENANT_SUPPLIER_RISK => Some(tenant_supplier_risk()),
        e if e == events::TENANT_CONCENTRATION => Some(tenant_concentration()),
        e if e == events::TENANT_OBLIGATION_AUDIT => Some(tenant_obligation_audit()),
        e if e == events::CONTRACT_PIPELINE_DRAFT => Some(contract_pipeline_draft()),
        e if e == events::CONTRACT_PIPELINE_NEGOTIATE => Some(contract_pipeline_negotiate()),
        e if e == events::CONTRACT_PIPELINE_CLOSE => Some(contract_pipeline_close()),
        _ => None,
    }
}

/// Next pipeline event after a human gate (contract pipeline choreography).
pub fn next_event(event: &str) -> Option<&'static str> {
    match normalize(event).as_str() {
        e if e == events::CONTRACT_PIPELINE_DRAFT => Some(events::CONTRACT_PIPELINE_NEGOTIATE),
        e if e == events::CONTRACT_PIPELINE_NEGOTIATE => Some(events::CONTRACT_PIPELINE_CLOSE),
        _ => None,
    }
}

pub fn event_names() -> &'static [&'static str] {
    events::all()
}

fn normalize(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

// --- Capability journey (TODO hop table) ------------------------------------

/// Capability journey: Lindle MCP pull → Pipeworx push, then MAS/Orleans hops.
///
/// MCP agents must be connected on fleet `procurement` (`mcp-lindle`, `pipeworx`).
/// Sequencer forwards prior hop results into later `data.prior_hops` (see coop-a2a).
fn capability_journey() -> Vec<SequenceHop> {
    let mut hops = mcp_pull_push();
    hops.extend([
        SequenceHop::cmd("1.discover", "mas", "clutch.read"),
        SequenceHop::cmd(
            "2.analyze.investigate",
            "agents-http",
            "investigate.execute",
        ),
        SequenceHop::cmd("2.analyze.correlate", "agents-http", "correlate.execute"),
        SequenceHop::cmd("2.analyze.finance", "mas", "finance.read"),
        SequenceHop::cmd("3.decide", "mas", "vote"),
        SequenceHop::cmd("4.negotiate.mas", "mas", "negotiate.execute"),
        SequenceHop::cmd("4.negotiate.lindle", "agents-http", "lindle.negotiate"),
        SequenceHop::cmd("5.act.contract_request", "agents-http", "contract.request"),
        SequenceHop::cmd("6.audit.runs", "agents-http", "runs.read"),
    ]);
    hops
}

/// Signal pull: who is risky + what renews (feeds Pipeworx queries).
pub fn mcp_lindle_signal_core() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.signal.suppliers", "mcp-lindle", "list-all-suppliers"),
        SequenceHop::cmd("1.signal.risk", "mcp-lindle", "top-risk-suppliers"),
        SequenceHop::cmd("1.signal.renewals", "mcp-lindle", "renewal-impact-analysis"),
    ]
}

/// Broader graph context (optional journeys).
pub fn mcp_lindle_pull_core() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("0.pull.suppliers", "mcp-lindle", "list-all-suppliers"),
        SequenceHop::cmd("0.pull.renewals", "mcp-lindle", "renewal-impact-analysis"),
        SequenceHop::cmd(
            "0.pull.concentration",
            "mcp-lindle",
            "supplier-concentration-analysis",
        ),
    ]
}

/// Lindle signals → OCDS coverage → tender search **per risky supplier**.
pub fn mcp_pull_push() -> Vec<SequenceHop> {
    let mut hops = mcp_lindle_signal_core();
    hops.push(SequenceHop::cmd(
        "2.market.coverage",
        "pipeworx",
        "oc_coverage",
    ));
    hops.push(SequenceHop::foreach(
        "3.market.tenders",
        "pipeworx",
        "oc_tender_search",
        "1.signal.risk",
        "query",
        "supplier_name",
    ));
    hops
}

/// Risk & renewal market scan: Lindle risk/renewals → coverage → tenders per risk name.
/// Needs `mcp-lindle` + `pipeworx` on fleet `procurement` (no MAS).
pub fn risk_renewal_market_scan() -> Vec<SequenceHop> {
    mcp_pull_push()
}

// --- Lindle tenant scenarios: pull mcp-lindle → push sinks --------------------
// Needs connected: mcp-lindle, pipeworx, mcp-enterprise-proc, mcp-zavora-proc,
// mcp-zavora-supplier (see scripts/connect-procurement-mcps.sh).

/// Renewals on Lindle → OCDS alternatives **per renewing supplier** → RFQ/budget → Zavora.
/// Write hops (`generate_rfq`, `rfq_create`) require `dry_run` or `allow_writes: true`.
pub fn tenant_renewal_watch() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.renewals", "mcp-lindle", "renewal-impact-analysis"),
        SequenceHop::cmd("2.contracts", "mcp-lindle", "list-all-contracts"),
        SequenceHop::cmd("3.obligations", "mcp-lindle", "obligation-status-check"),
        SequenceHop::cmd("4.coverage", "pipeworx", "oc_coverage"),
        SequenceHop::foreach(
            "5.tenders",
            "pipeworx",
            "oc_tender_search",
            "1.renewals",
            "query",
            "supplier_name",
        ),
        SequenceHop::cmd("6.policy", "mcp-enterprise-proc", "search_policy"),
        SequenceHop::cmd(
            "7.budget",
            "mcp-enterprise-proc",
            "check_budget_availability",
        ),
        SequenceHop::write_cmd("8.rfq_doc", "mcp-enterprise-proc", "generate_rfq"),
        SequenceHop::write_cmd("9.rfq_sandbox", "mcp-zavora-proc", "rfq_create"),
    ]
}

/// Risky suppliers on Lindle → fan-out vendor risk → enterprise/SRM → OCDS per name.
pub fn tenant_supplier_risk() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.suppliers", "mcp-lindle", "list-all-suppliers"),
        SequenceHop::cmd("2.top_risk", "mcp-lindle", "top-risk-suppliers"),
        SequenceHop::foreach(
            "3.vendor_risk",
            "mcp-lindle",
            "vendor-risk-analysis",
            "2.top_risk",
            "vendor_name",
            "supplier_name",
        ),
        SequenceHop::cmd("4.assess", "mcp-enterprise-proc", "assess_supplier_risk"),
        SequenceHop::cmd("5.policy", "mcp-enterprise-proc", "search_policy"),
        SequenceHop::cmd("6.scorecard", "mcp-zavora-supplier", "scorecard"),
        SequenceHop::cmd("7.sources", "mcp-zavora-supplier", "find_item_sources"),
        SequenceHop::foreach(
            "8.tenders",
            "pipeworx",
            "oc_tender_search",
            "2.top_risk",
            "query",
            "supplier_name",
        ),
    ]
}

/// Concentration on Lindle → OCDS market **per risk name** → enterprise + Zavora spend.
pub fn tenant_concentration() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.suppliers", "mcp-lindle", "list-all-suppliers"),
        SequenceHop::cmd(
            "2.concentration",
            "mcp-lindle",
            "supplier-concentration-analysis",
        ),
        SequenceHop::cmd("3.risk", "mcp-lindle", "top-risk-suppliers"),
        SequenceHop::cmd("4.coverage", "pipeworx", "oc_coverage"),
        SequenceHop::foreach(
            "5.tenders",
            "pipeworx",
            "oc_tender_search",
            "3.risk",
            "query",
            "supplier_name",
        ),
        SequenceHop::cmd("6.recent", "pipeworx", "oc_recent"),
        SequenceHop::cmd("7.spend_cat", "mcp-enterprise-proc", "spend_by_category"),
        SequenceHop::cmd("8.spend_z", "mcp-zavora-proc", "spend_analysis"),
        SequenceHop::cmd("9.sources", "mcp-zavora-supplier", "find_item_sources"),
    ]
}

/// Contract/invoice/obligation spine → fan-out deps → policy → Zavora spend.
pub fn tenant_obligation_audit() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.contracts", "mcp-lindle", "list-all-contracts"),
        SequenceHop::cmd("2.invoices", "mcp-lindle", "list-all-invoices"),
        SequenceHop::cmd("3.obligations", "mcp-lindle", "obligation-status-check"),
        SequenceHop::foreach(
            "4.deps",
            "mcp-lindle",
            "contract-dependency-lookup",
            "1.contracts",
            "contract_id",
            "id",
        ),
        SequenceHop::cmd("5.policy", "mcp-enterprise-proc", "search_policy"),
        SequenceHop::cmd("6.suppliers_z", "mcp-zavora-proc", "supplier_list"),
        SequenceHop::cmd("7.spend_z", "mcp-zavora-proc", "spend_analysis"),
        SequenceHop::cmd("8.srm", "mcp-zavora-supplier", "list_suppliers"),
    ]
}

// --- Contract pipeline (TODO JSON sequences) --------------------------------

fn contract_pipeline_draft() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1", "agents-http", "contract.request"),
        SequenceHop::cmd("2", "agents-http", "contract.draft"),
        SequenceHop::cmd("3", "agents-http", "contract.dpa"),
        SequenceHop::gate("4", "human.review_drafts"),
    ]
}

fn contract_pipeline_negotiate() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1", "mas", "negotiate.execute"),
        SequenceHop::cmd("2", "agents-http", "lindle.negotiate"),
        SequenceHop::gate("3", "human.approve_terms"),
    ]
}

fn contract_pipeline_close() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1", "mas", "vote"),
        SequenceHop::cmd("2", "mas", "vote"),
        SequenceHop::gate("3", "human.legal_approval"),
        SequenceHop::gate("4", "human.signature"),
    ]
}

// --- Resolve ----------------------------------------------------------------

pub fn resolve_sequence(payload: &Value) -> Result<ResolvedSequence> {
    let on = payload
        .get("on")
        .or_else(|| payload.get("event"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut hops = Vec::new();
    if let Some(ref event) = on {
        hops = stage_for(event).ok_or_else(|| {
            anyhow::anyhow!("unknown event `{event}` — try {}", event_names().join(", "))
        })?;
    }

    if let Some(arr) = payload.get("sequence").and_then(|v| v.as_array()) {
        hops.extend(parse_injected(arr)?);
    }

    if hops.is_empty() {
        bail!(
            "procurement.sequence needs `on` ({}) and/or `sequence[]`",
            event_names().join(", ")
        );
    }

    let next = on.as_deref().and_then(next_event).map(str::to_string);
    Ok(ResolvedSequence { on, next, hops })
}

#[derive(Clone, Debug)]
pub struct ResolvedSequence {
    pub on: Option<String>,
    pub next: Option<String>,
    pub hops: Vec<SequenceHop>,
}

fn parse_injected(arr: &[Value]) -> Result<Vec<SequenceHop>> {
    let mut out = Vec::new();
    for (i, row) in arr.iter().enumerate() {
        let id = row
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("inject.{}", i + 1));
        let target = row
            .get("target_agent")
            .or_else(|| row.get("target"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("sequence[{i}] missing target_agent"))?
            .to_string();
        let skill = row
            .get("skill")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("sequence[{i}] missing skill"))?
            .to_string();
        let human_gate = row
            .get("human_gate")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let write = row
            .get("write")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let foreach = row.get("foreach").and_then(|f| {
            let prior = f.get("prior_hop")?.as_str()?.to_string();
            let item_arg = f
                .get("item_arg")
                .and_then(|v| v.as_str())
                .unwrap_or("id")
                .to_string();
            let item_field = f
                .get("item_field")
                .and_then(|v| v.as_str())
                .unwrap_or(item_arg.as_str())
                .to_string();
            let max = f
                .get("max")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(FOREACH_CAP)
                .min(FOREACH_CAP);
            Some(ForeachSpec {
                prior_hop: prior,
                item_arg,
                item_field,
                max,
            })
        });
        out.push(SequenceHop {
            id,
            target_agent: target,
            skill,
            human_gate,
            foreach,
            write,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn capability_matches_todo_hop_table() {
        let h = stage_for(events::CAPABILITY_JOURNEY).unwrap();
        assert_eq!(h[0].id, "1.signal.suppliers");
        assert_eq!(h[0].target_agent, "mcp-lindle");
        assert_eq!(h[4].id, "3.market.tenders");
        assert!(h[4].foreach.is_some());
        assert_eq!(h[4].target_agent, "pipeworx");
        assert_eq!(h[5].id, "1.discover");
        assert_eq!(h[5].skill, "clutch.read");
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
    fn draft_matches_todo_json_and_next() {
        let h = stage_for(events::CONTRACT_PIPELINE_DRAFT).unwrap();
        assert_eq!(h.len(), 4);
        assert!(h[3].human_gate);
        assert_eq!(h[3].skill, "human.review_drafts");
        assert_eq!(
            next_event(events::CONTRACT_PIPELINE_DRAFT),
            Some(events::CONTRACT_PIPELINE_NEGOTIATE)
        );
    }

    #[test]
    fn resolve_on_pipeline_draft() {
        let r = resolve_sequence(&json!({"on": "contract.pipeline.draft"})).unwrap();
        assert_eq!(r.on.as_deref(), Some("contract.pipeline.draft"));
        assert_eq!(r.next.as_deref(), Some(events::CONTRACT_PIPELINE_NEGOTIATE));
    }

    #[test]
    fn no_flow_aliases() {
        assert!(stage_for("flow1").is_none());
        assert!(stage_for("flow2a").is_none());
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
}
