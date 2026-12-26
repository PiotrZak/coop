//! Category: Capability — full end-to-end capability journey.

use crate::domain::SequenceHop;
use crate::procurement::agents::{LINDLE_HTTP, MAS};
use crate::procurement::signals::mcp_pull_push;

/// Lindle MCP pull → Pipeworx push, then Exa / MAS / Lindle HTTP hops.
///
/// `1.discover` is live web research via Exa (`web_search_exa`). It needs a search `query`
/// supplied by the caller — `steps["1.discover"].query` (or a shared `data.query`).
/// It replaces the old `mas` / `clutch.read` hop, which MAS never exposed a route for.
/// MCP agents must be connected on fleet `procurement` (`mcp-lindle`, `pipeworx`, `exa`).
pub fn capability_journey() -> Vec<SequenceHop> {
    let mut hops = mcp_pull_push();
    hops.extend([
        SequenceHop::cmd("1.discover", "exa", "web_search_exa"),
        SequenceHop::cmd("2.analyze.investigate", LINDLE_HTTP, "investigate.execute"),
        SequenceHop::cmd("2.analyze.correlate", LINDLE_HTTP, "correlate.execute"),
        SequenceHop::cmd("2.analyze.finance", MAS, "finance.read"),
        SequenceHop::cmd("3.decide", MAS, "vote"),
        SequenceHop::cmd("4.negotiate.mas", MAS, "negotiate.execute"),
        SequenceHop::cmd("4.negotiate.lindle", LINDLE_HTTP, "lindle.negotiate"),
        SequenceHop::cmd("5.act.contract_request", LINDLE_HTTP, "contract.request"),
        SequenceHop::cmd("6.audit.runs", LINDLE_HTTP, "runs.read"),
    ]);
    hops
}
