//! Category: Signals — Lindle tenant graph pulls and OCDS market scan.

use crate::domain::SequenceHop;
use crate::procurement::agents::{MCP_LINDLE, PIPEWORX};

/// Signal pull: supplier catalog + high-risk suppliers + renewing contracts.
pub fn mcp_lindle_signal_core() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1.signal.suppliers", MCP_LINDLE, "list-all-suppliers"),
        SequenceHop::cmd("1.signal.risk", MCP_LINDLE, "top-risk-suppliers"),
        SequenceHop::cmd("1.signal.renewals", MCP_LINDLE, "renewal-impact-analysis"),
    ]
}

/// Broader graph context (optional journeys).
pub fn mcp_lindle_pull_core() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("0.pull.suppliers", MCP_LINDLE, "list-all-suppliers"),
        SequenceHop::cmd("0.pull.renewals", MCP_LINDLE, "renewal-impact-analysis"),
        SequenceHop::cmd(
            "0.pull.concentration",
            MCP_LINDLE,
            "supplier-concentration-analysis",
        ),
    ]
}

/// Lindle signals → OCDS coverage → tender search per risky supplier.
pub fn mcp_pull_push() -> Vec<SequenceHop> {
    let mut hops = mcp_lindle_signal_core();
    hops.push(SequenceHop::cmd(
        "2.market.coverage",
        PIPEWORX,
        "oc_coverage",
    ));
    hops.push(SequenceHop::foreach(
        "3.market.tenders",
        PIPEWORX,
        "oc_tender_search",
        "1.signal.risk",
        "query",
        "supplier_name",
    ));
    hops
}

/// Risk & renewal market scan: requires `mcp-lindle` + `pipeworx` (no MAS).
pub fn risk_renewal_market_scan() -> Vec<SequenceHop> {
    mcp_pull_push()
}
