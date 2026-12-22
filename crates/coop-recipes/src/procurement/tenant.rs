//! Category: Tenant scenarios — multi-MCP pull-from-Lindle, push-to-sinks journeys.

use crate::domain::SequenceHop;
use crate::procurement::agents::{
    MCP_ENTERPRISE_PROC, MCP_LINDLE, MCP_ZAVORA_PROC, MCP_ZAVORA_SUPPLIER, PIPEWORX,
};

/// Renewals → OCDS alternatives per renewing supplier → RFQ/budget → Zavora RFQ.
/// Write hops (`generate_rfq`, `rfq_create`) require `dry_run` or `allow_writes: true`.
pub fn tenant_renewal_watch() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.renewals", MCP_LINDLE, "renewal-impact-analysis"),
        SequenceHop::cmd("2.contracts", MCP_LINDLE, "list-all-contracts"),
        SequenceHop::cmd("3.obligations", MCP_LINDLE, "obligation-status-check"),
        SequenceHop::cmd("4.coverage", PIPEWORX, "oc_coverage"),
        SequenceHop::foreach(
            "5.tenders",
            PIPEWORX,
            "oc_tender_search",
            "1.renewals",
            "query",
            "supplier_name",
        ),
        SequenceHop::cmd("6.policy", MCP_ENTERPRISE_PROC, "search_policy"),
        SequenceHop::cmd("7.budget", MCP_ENTERPRISE_PROC, "check_budget_availability"),
        SequenceHop::write_cmd("8.rfq_doc", MCP_ENTERPRISE_PROC, "generate_rfq"),
        SequenceHop::write_cmd("9.rfq_sandbox", MCP_ZAVORA_PROC, "rfq_create"),
    ]
}

/// Risky suppliers → fan-out vendor risk → enterprise/SRM → OCDS per name.
pub fn tenant_supplier_risk() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.suppliers", MCP_LINDLE, "list-all-suppliers"),
        SequenceHop::cmd("2.top_risk", MCP_LINDLE, "top-risk-suppliers"),
        SequenceHop::foreach(
            "3.vendor_risk",
            MCP_LINDLE,
            "vendor-risk-analysis",
            "2.top_risk",
            "vendor_name",
            "supplier_name",
        ),
        SequenceHop::cmd("4.assess", MCP_ENTERPRISE_PROC, "assess_supplier_risk"),
        SequenceHop::cmd("5.policy", MCP_ENTERPRISE_PROC, "search_policy"),
        SequenceHop::cmd("6.scorecard", MCP_ZAVORA_SUPPLIER, "scorecard"),
        SequenceHop::cmd("7.sources", MCP_ZAVORA_SUPPLIER, "find_item_sources"),
        SequenceHop::foreach(
            "8.tenders",
            PIPEWORX,
            "oc_tender_search",
            "2.top_risk",
            "query",
            "supplier_name",
        ),
    ]
}

/// Concentration → OCDS market per risk name → enterprise + Zavora spend.
pub fn tenant_concentration() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.suppliers", MCP_LINDLE, "list-all-suppliers"),
        SequenceHop::cmd(
            "2.concentration",
            MCP_LINDLE,
            "supplier-concentration-analysis",
        ),
        SequenceHop::cmd("3.risk", MCP_LINDLE, "top-risk-suppliers"),
        SequenceHop::cmd("4.coverage", PIPEWORX, "oc_coverage"),
        SequenceHop::foreach(
            "5.tenders",
            PIPEWORX,
            "oc_tender_search",
            "3.risk",
            "query",
            "supplier_name",
        ),
        SequenceHop::cmd("6.recent", PIPEWORX, "oc_recent"),
        SequenceHop::cmd("7.spend_cat", MCP_ENTERPRISE_PROC, "spend_by_category"),
        SequenceHop::cmd("8.spend_z", MCP_ZAVORA_PROC, "spend_analysis"),
        SequenceHop::cmd("9.sources", MCP_ZAVORA_SUPPLIER, "find_item_sources"),
    ]
}

/// Contract/invoice/obligation spine → fan-out deps → policy → Zavora spend.
pub fn tenant_obligation_audit() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.contracts", MCP_LINDLE, "list-all-contracts"),
        SequenceHop::cmd("2.invoices", MCP_LINDLE, "list-all-invoices"),
        SequenceHop::cmd("3.obligations", MCP_LINDLE, "obligation-status-check"),
        SequenceHop::foreach(
            "4.deps",
            MCP_LINDLE,
            "contract-dependency-lookup",
            "1.contracts",
            "contract_id",
            "id",
        ),
        SequenceHop::cmd("5.policy", MCP_ENTERPRISE_PROC, "search_policy"),
        SequenceHop::cmd("6.suppliers_z", MCP_ZAVORA_PROC, "supplier_list"),
        SequenceHop::cmd("7.spend_z", MCP_ZAVORA_PROC, "spend_analysis"),
        SequenceHop::cmd("8.srm", MCP_ZAVORA_SUPPLIER, "list_suppliers"),
    ]
}
