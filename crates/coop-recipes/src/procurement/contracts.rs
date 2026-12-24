//! Category: Contract pipeline — draft → negotiate → close stages.

use crate::domain::SequenceHop;
use crate::procurement::agents::{LINDLE_HTTP, MAS};

pub fn contract_pipeline_draft() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1", LINDLE_HTTP, "contract.request"),
        SequenceHop::cmd("2", LINDLE_HTTP, "contract.draft"),
        SequenceHop::cmd("3", LINDLE_HTTP, "contract.dpa"),
        SequenceHop::gate("4", "human.review_drafts"),
    ]
}

pub fn contract_pipeline_negotiate() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1", MAS, "negotiate.execute"),
        SequenceHop::cmd("2", LINDLE_HTTP, "lindle.negotiate"),
        SequenceHop::gate("3", "human.approve_terms"),
    ]
}

pub fn contract_pipeline_close() -> Vec<SequenceHop> {
    vec![
        SequenceHop::cmd("1", MAS, "vote"),
        SequenceHop::cmd("2", MAS, "vote"),
        SequenceHop::gate("3", "human.legal_approval"),
        SequenceHop::gate("4", "human.signature"),
    ]
}
