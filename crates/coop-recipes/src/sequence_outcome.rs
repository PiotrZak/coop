//! Typed hop / run outcomes for sequence honesty (shared by Temporal + in-hub sequencer).

use serde_json::{json, Value};

/// Per-hop execution status (never treat stub as `Ok`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopStatus {
    Ok,
    Stubbed,
    Error,
    Partial,
    Skipped,
    AwaitingHuman,
    BlockedWrite,
    Planned,
    PlannedMissingAgent,
    PlannedHumanGate,
    Other,
}

impl HopStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Stubbed => "stubbed",
            Self::Error => "error",
            Self::Partial => "partial",
            Self::Skipped => "skipped",
            Self::AwaitingHuman => "awaiting_human",
            Self::BlockedWrite => "blocked_write",
            Self::Planned => "planned",
            Self::PlannedMissingAgent => "planned_missing_agent",
            Self::PlannedHumanGate => "planned_human_gate",
            Self::Other => "other",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "ok" => Self::Ok,
            "stubbed" => Self::Stubbed,
            "error" => Self::Error,
            "partial" => Self::Partial,
            "skipped" => Self::Skipped,
            "awaiting_human" => Self::AwaitingHuman,
            "blocked_write" => Self::BlockedWrite,
            "planned" => Self::Planned,
            "planned_missing_agent" => Self::PlannedMissingAgent,
            "planned_human_gate" => Self::PlannedHumanGate,
            _ => Self::Other,
        }
    }

    pub fn from_value(h: &Value) -> Self {
        Self::parse(h.get("status").and_then(|v| v.as_str()).unwrap_or(""))
    }
}

/// Payload quality classification for a hop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopQuality {
    Real,
    Empty,
    Stubbed,
    Failed,
    AwaitingApproval,
}

impl HopQuality {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Real => "real",
            Self::Empty => "empty",
            Self::Stubbed => "stubbed",
            Self::Failed => "failed",
            Self::AwaitingApproval => "awaiting_approval",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "real" => Some(Self::Real),
            "empty" => Some(Self::Empty),
            "stubbed" => Some(Self::Stubbed),
            "failed" => Some(Self::Failed),
            "awaiting_approval" => Some(Self::AwaitingApproval),
            _ => None,
        }
    }

    pub fn from_value(h: &Value) -> Option<Self> {
        h.get("quality")
            .and_then(|v| v.as_str())
            .and_then(Self::parse)
    }

    /// Status for a successful dispatch given quality.
    pub fn to_hop_status(self) -> HopStatus {
        match self {
            Self::Stubbed | Self::Empty => HopStatus::Stubbed,
            Self::Failed => HopStatus::Error,
            Self::AwaitingApproval => HopStatus::AwaitingHuman,
            Self::Real => HopStatus::Ok,
        }
    }
}

/// Run-level honesty state (drives Redis + A2A Task mapping).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Completed,
    CompletedWithWarnings,
    Partial,
    Failed,
    AwaitingHuman,
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::CompletedWithWarnings => "completed_with_warnings",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::AwaitingHuman => "awaiting_human",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "completed" => Some(Self::Completed),
            "completed_with_warnings" => Some(Self::CompletedWithWarnings),
            "partial" => Some(Self::Partial),
            "failed" => Some(Self::Failed),
            "awaiting_human" => Some(Self::AwaitingHuman),
            _ => None,
        }
    }

    pub fn ok(self) -> bool {
        matches!(self, Self::Completed | Self::CompletedWithWarnings)
    }

    pub fn partial(self) -> bool {
        matches!(self, Self::Partial)
    }

    /// Redis `coop:result` status string.
    pub fn persist_status(self) -> &'static str {
        match self {
            Self::AwaitingHuman => "awaiting_human",
            Self::Partial => "partial",
            Self::Failed => "error",
            Self::Completed | Self::CompletedWithWarnings => "ok",
        }
    }
}

/// Aggregate quality counters for a run.
pub fn quality_report(hops: &[Value]) -> Value {
    let mut real = 0u32;
    let mut empty = 0u32;
    let mut stubbed = 0u32;
    let mut failed = 0u32;
    let mut awaiting_approval = 0u32;
    let mut skipped = 0u32;
    for h in hops {
        if let Some(children) = h.get("results").and_then(|v| v.as_array()) {
            for c in children {
                tally_hop(
                    c,
                    &mut real,
                    &mut empty,
                    &mut stubbed,
                    &mut failed,
                    &mut awaiting_approval,
                    &mut skipped,
                );
            }
            continue;
        }
        tally_hop(
            h,
            &mut real,
            &mut empty,
            &mut stubbed,
            &mut failed,
            &mut awaiting_approval,
            &mut skipped,
        );
    }
    let accounted = real + stubbed + failed + awaiting_approval + skipped;
    let fully_real = stubbed == 0 && failed == 0 && awaiting_approval == 0 && real > 0;
    let summary = format!(
        "{real} of {accounted} hops real, {stubbed} stubbed, {failed} failed, {awaiting_approval} awaiting approval"
    );
    json!({
        "real": real,
        "empty": empty,
        "stubbed": stubbed,
        "failed": failed,
        "awaiting_approval": awaiting_approval,
        "skipped": skipped,
        "fully_real": fully_real,
        "summary": summary,
        "total_hops": hops.len(),
    })
}

fn tally_hop(
    h: &Value,
    real: &mut u32,
    empty: &mut u32,
    stubbed: &mut u32,
    failed: &mut u32,
    awaiting_approval: &mut u32,
    skipped: &mut u32,
) {
    if let Some(q) = HopQuality::from_value(h) {
        match q {
            HopQuality::Real => *real += 1,
            HopQuality::Empty => {
                *empty += 1;
                *stubbed += 1;
            }
            HopQuality::Stubbed => *stubbed += 1,
            HopQuality::Failed => *failed += 1,
            HopQuality::AwaitingApproval => *awaiting_approval += 1,
        }
        return;
    }
    match HopStatus::from_value(h) {
        HopStatus::Ok => *real += 1,
        HopStatus::Stubbed => *stubbed += 1,
        HopStatus::Skipped => *skipped += 1,
        HopStatus::AwaitingHuman => *awaiting_approval += 1,
        HopStatus::Error | HopStatus::BlockedWrite | HopStatus::Partial => *failed += 1,
        _ => {}
    }
}

/// Derive run-level honesty from hop rows + failed leaf ids + optional awaiting gate.
pub fn derive_run_state(
    results: &[Value],
    failed_hops: &[String],
    awaiting: Option<&String>,
) -> RunState {
    if awaiting.is_some() {
        return RunState::AwaitingHuman;
    }
    let has_real_ok = results.iter().any(|h| {
        HopStatus::from_value(h) == HopStatus::Ok
            || h.get("results")
                .and_then(|v| v.as_array())
                .is_some_and(|cs| cs.iter().any(|c| HopStatus::from_value(c) == HopStatus::Ok))
    });
    let has_stub = results.iter().any(|h| {
        HopStatus::from_value(h) == HopStatus::Stubbed
            || HopQuality::from_value(h) == Some(HopQuality::Stubbed)
            || h.get("results")
                .and_then(|v| v.as_array())
                .is_some_and(|cs| {
                    cs.iter()
                        .any(|c| HopStatus::from_value(c) == HopStatus::Stubbed)
                })
    });
    if failed_hops.is_empty() {
        if has_stub {
            return RunState::CompletedWithWarnings;
        }
        return RunState::Completed;
    }
    if has_real_ok {
        return RunState::Partial;
    }
    RunState::Failed
}

/// Slim hop rows for `prior_hops` / Redis `hops_json` summaries.
pub fn summarize_hops(hops: &[Value]) -> Vec<Value> {
    hops.iter()
        .map(|h| {
            json!({
                "id": h.get("id"),
                "target_agent": h.get("target_agent"),
                "skill": h.get("skill"),
                "status": h.get("status"),
                "error": h.get("error"),
                "quality": h.get("quality"),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_only_run_is_completed_with_warnings() {
        let hops = vec![json!({"id":"s","status":"stubbed","quality":"stubbed"})];
        assert_eq!(
            derive_run_state(&hops, &[], None),
            RunState::CompletedWithWarnings
        );
    }

    #[test]
    fn awaiting_overrides_failures() {
        let hops = vec![json!({"id":"w","status":"awaiting_human"})];
        let failed = vec!["x".into()];
        assert_eq!(
            derive_run_state(&hops, &failed, Some(&"w".into())),
            RunState::AwaitingHuman
        );
    }

    #[test]
    fn quality_from_stub_maps_status() {
        assert_eq!(HopQuality::Stubbed.to_hop_status(), HopStatus::Stubbed);
        assert_eq!(HopQuality::Real.to_hop_status(), HopStatus::Ok);
    }
}
