//! Human gate rules — normalize ids; authorize speakers (no I/O).

use crate::types::{GateDecision, GateDecisionKind};

pub const REVIEW_DRAFTS: &str = "human.review_drafts";

/// Normalize aliases from journey hop ids / CLI into the canonical gate skill.
pub fn normalize_gate_id(raw: &str) -> String {
    match raw {
        "4" | "human.review_drafts" | "review_drafts" => REVIEW_DRAFTS.into(),
        other => other.to_string(),
    }
}

pub fn normalize_decision(mut decision: GateDecision) -> GateDecision {
    decision.gate_id = normalize_gate_id(&decision.gate_id);
    decision
}

pub fn is_approve(decision: &GateDecision) -> bool {
    decision.decision == GateDecisionKind::Approve
}

pub fn is_changes(decision: &GateDecision) -> bool {
    decision.decision == GateDecisionKind::Changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_aliases() {
        assert_eq!(normalize_gate_id("4"), REVIEW_DRAFTS);
        assert_eq!(normalize_gate_id("review_drafts"), REVIEW_DRAFTS);
        assert_eq!(normalize_gate_id("human.approve_terms"), "human.approve_terms");
    }
}
