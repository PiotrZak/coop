//! Typed hop / run outcomes for honest execution reporting.

use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopStatus {
    Ok,
    Stubbed,
    Error,
    Partial,
    Skipped,
    AwaitingHuman,
}

impl HopStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Stubbed => "stubbed",
            Self::Error => "error",
            Self::Partial => "partial",
            Self::Skipped => "skipped",
            Self::AwaitingHuman => "awaiting_human",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "ok" => Self::Ok,
            "stubbed" => Self::Stubbed,
            "error" | "blocked_write" => Self::Error,
            "partial" => Self::Partial,
            "skipped" => Self::Skipped,
            "awaiting_human" => Self::AwaitingHuman,
            _ => return None,
        })
    }

    pub fn from_value(h: &Value) -> Option<Self> {
        h.get("status")
            .and_then(|v| v.as_str())
            .and_then(Self::parse)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopQuality {
    Real,
    Stubbed,
    Failed,
    AwaitingApproval,
}

impl HopQuality {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Real => "real",
            Self::Stubbed => "stubbed",
            Self::Failed => "failed",
            Self::AwaitingApproval => "awaiting_approval",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "real" => Self::Real,
            "empty" | "stubbed" => Self::Stubbed,
            "failed" => Self::Failed,
            "awaiting_approval" => Self::AwaitingApproval,
            _ => return None,
        })
    }

    pub fn from_value(h: &Value) -> Option<Self> {
        h.get("quality")
            .and_then(|v| v.as_str())
            .and_then(Self::parse)
    }

    pub const fn to_hop_status(self) -> HopStatus {
        match self {
            Self::Stubbed => HopStatus::Stubbed,
            Self::Failed => HopStatus::Error,
            Self::AwaitingApproval => HopStatus::AwaitingHuman,
            Self::Real => HopStatus::Ok,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Completed,
    CompletedWithWarnings,
    Partial,
    Failed,
    AwaitingHuman,
}

impl RunState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::CompletedWithWarnings => "completed_with_warnings",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::AwaitingHuman => "awaiting_human",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "completed" => Self::Completed,
            "completed_with_warnings" => Self::CompletedWithWarnings,
            "partial" => Self::Partial,
            "failed" => Self::Failed,
            "awaiting_human" => Self::AwaitingHuman,
            _ => return None,
        })
    }

    pub const fn ok(self) -> bool {
        matches!(self, Self::Completed | Self::CompletedWithWarnings)
    }

    pub const fn partial(self) -> bool {
        matches!(self, Self::Partial)
    }

    pub const fn persist_status(self) -> &'static str {
        match self {
            Self::AwaitingHuman => "awaiting_human",
            Self::Partial => "partial",
            Self::Failed => "error",
            Self::Completed | Self::CompletedWithWarnings => "ok",
        }
    }
}

/// Value object accumulating hop quality counts without mutable out-params.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QualityCounts {
    pub real: u32,
    pub stubbed: u32,
    pub failed: u32,
    pub awaiting_approval: u32,
    pub skipped: u32,
}

impl QualityCounts {
    pub fn record(&mut self, hop: &Value) {
        if HopStatus::from_value(hop) == Some(HopStatus::Skipped) {
            self.skipped += 1;
            return;
        }
        if let Some(q) = HopQuality::from_value(hop) {
            match q {
                HopQuality::Real => self.real += 1,
                HopQuality::Stubbed => self.stubbed += 1,
                HopQuality::Failed => self.failed += 1,
                HopQuality::AwaitingApproval => self.awaiting_approval += 1,
            }
            return;
        }
        match HopStatus::from_value(hop) {
            Some(HopStatus::Ok) => self.real += 1,
            Some(HopStatus::Stubbed) => self.stubbed += 1,
            Some(HopStatus::Skipped) => self.skipped += 1,
            Some(HopStatus::AwaitingHuman) => self.awaiting_approval += 1,
            Some(HopStatus::Error | HopStatus::Partial) => self.failed += 1,
            None => {}
        }
    }

    pub const fn accounted(self) -> u32 {
        self.real + self.stubbed + self.failed + self.awaiting_approval + self.skipped
    }

    pub const fn fully_real(self) -> bool {
        self.stubbed == 0 && self.failed == 0 && self.awaiting_approval == 0 && self.real > 0
    }

    pub fn from_hops(hops: &[Value]) -> Self {
        let mut counts = Self::default();
        for hop in hops {
            if let Some(children) = hop.get("results").and_then(|v| v.as_array()) {
                for child in children {
                    counts.record(child);
                }
            } else {
                counts.record(hop);
            }
        }
        counts
    }
}

pub fn quality_report(hops: &[Value]) -> Value {
    let counts = QualityCounts::from_hops(hops);
    let accounted = counts.accounted();
    json!({
        "real": counts.real,
        "empty": 0,
        "stubbed": counts.stubbed,
        "failed": counts.failed,
        "awaiting_approval": counts.awaiting_approval,
        "skipped": counts.skipped,
        "fully_real": counts.fully_real(),
        "summary": format!(
            "{} of {accounted} hops real, {} stubbed, {} failed, {} awaiting approval",
            counts.real, counts.stubbed, counts.failed, counts.awaiting_approval
        ),
        "total_hops": hops.len(),
    })
}

fn any_status(results: &[Value], want: HopStatus) -> bool {
    results.iter().any(|h| {
        HopStatus::from_value(h) == Some(want)
            || h.get("results")
                .and_then(|v| v.as_array())
                .is_some_and(|cs| cs.iter().any(|c| HopStatus::from_value(c) == Some(want)))
    })
}

pub fn derive_run_state(
    results: &[Value],
    failed_hops: &[String],
    awaiting: Option<&String>,
) -> RunState {
    if awaiting.is_some() {
        return RunState::AwaitingHuman;
    }
    if failed_hops.is_empty() {
        return if any_status(results, HopStatus::Stubbed) {
            RunState::CompletedWithWarnings
        } else {
            RunState::Completed
        };
    }
    if any_status(results, HopStatus::Ok) {
        RunState::Partial
    } else {
        RunState::Failed
    }
}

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
    fn skipped_status_counts_as_skipped_even_with_quality_field() {
        let hops = vec![
            json!({"id":"a","status":"skipped","quality":"real"}),
            json!({"id":"b","status":"skipped","quality":"failed"}),
            json!({"id":"c","status":"ok","quality":"real"}),
        ];
        let report = quality_report(&hops);
        assert_eq!(report["skipped"], 2);
        assert_eq!(report["real"], 1);
        assert_eq!(report["failed"], 0);
        assert_eq!(report["fully_real"], true);
    }

    #[test]
    fn awaiting_overrides_failures() {
        assert_eq!(
            derive_run_state(
                &[json!({"id":"w","status":"awaiting_human"})],
                &["x".into()],
                Some(&"w".into())
            ),
            RunState::AwaitingHuman
        );
    }
}
