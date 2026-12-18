//! Typed hop / run outcomes for sequence honesty.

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
    pub fn as_str(self) -> &'static str {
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
    pub fn as_str(self) -> &'static str {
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

    pub fn to_hop_status(self) -> HopStatus {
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
        Some(match raw {
            "completed" => Self::Completed,
            "completed_with_warnings" => Self::CompletedWithWarnings,
            "partial" => Self::Partial,
            "failed" => Self::Failed,
            "awaiting_human" => Self::AwaitingHuman,
            _ => return None,
        })
    }

    pub fn ok(self) -> bool {
        matches!(self, Self::Completed | Self::CompletedWithWarnings)
    }

    pub fn partial(self) -> bool {
        matches!(self, Self::Partial)
    }

    pub fn persist_status(self) -> &'static str {
        match self {
            Self::AwaitingHuman => "awaiting_human",
            Self::Partial => "partial",
            Self::Failed => "error",
            Self::Completed | Self::CompletedWithWarnings => "ok",
        }
    }
}

fn tally(
    h: &Value,
    real: &mut u32,
    stubbed: &mut u32,
    failed: &mut u32,
    awaiting: &mut u32,
    skipped: &mut u32,
) {
    if let Some(q) = HopQuality::from_value(h) {
        match q {
            HopQuality::Real => *real += 1,
            HopQuality::Stubbed => *stubbed += 1,
            HopQuality::Failed => *failed += 1,
            HopQuality::AwaitingApproval => *awaiting += 1,
        }
        return;
    }
    match HopStatus::from_value(h) {
        Some(HopStatus::Ok) => *real += 1,
        Some(HopStatus::Stubbed) => *stubbed += 1,
        Some(HopStatus::Skipped) => *skipped += 1,
        Some(HopStatus::AwaitingHuman) => *awaiting += 1,
        Some(HopStatus::Error | HopStatus::Partial) => *failed += 1,
        _ => {}
    }
}

pub fn quality_report(hops: &[Value]) -> Value {
    let mut real = 0u32;
    let mut stubbed = 0u32;
    let mut failed = 0u32;
    let mut awaiting_approval = 0u32;
    let mut skipped = 0u32;
    for h in hops {
        if let Some(children) = h.get("results").and_then(|v| v.as_array()) {
            for c in children {
                tally(
                    c,
                    &mut real,
                    &mut stubbed,
                    &mut failed,
                    &mut awaiting_approval,
                    &mut skipped,
                );
            }
        } else {
            tally(
                h,
                &mut real,
                &mut stubbed,
                &mut failed,
                &mut awaiting_approval,
                &mut skipped,
            );
        }
    }
    let accounted = real + stubbed + failed + awaiting_approval + skipped;
    json!({
        "real": real,
        "empty": 0,
        "stubbed": stubbed,
        "failed": failed,
        "awaiting_approval": awaiting_approval,
        "skipped": skipped,
        "fully_real": stubbed == 0 && failed == 0 && awaiting_approval == 0 && real > 0,
        "summary": format!(
            "{real} of {accounted} hops real, {stubbed} stubbed, {failed} failed, {awaiting_approval} awaiting approval"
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

/// Compact hop table from a sequence artifact JSON string (for Redis `hops_json`).
pub fn hops_summary_json(artifact_json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(artifact_json).ok()?;
    let hops = v
        .pointer("/artifact/data/hops")
        .or_else(|| v.pointer("/data/hops"))
        .or_else(|| v.get("hops"))?
        .as_array()?;
    serde_json::to_string(&summarize_hops(hops)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hops_summary_from_sequence_artifact() {
        let raw = r#"{"artifact":{"data":{"hops":[
          {"id":"0.pull.suppliers","target_agent":"mcp-lindle","skill":"list-all-suppliers","status":"ok"},
          {"id":"0.push.ocds","target_agent":"pipeworx","skill":"oc_tender_search","status":"ok"}
        ]}}}"#;
        let s = hops_summary_json(raw).expect("summary");
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 2);
        assert_eq!(v[0]["target_agent"], "mcp-lindle");
        assert_eq!(v[1]["target_agent"], "pipeworx");
    }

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
