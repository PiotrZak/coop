//! Sequence resolution use case over any [`RecipeCatalog`].

use crate::domain::{ForeachSpec, RecipeCatalog, ResolvedSequence, SequenceHop, FOREACH_CAP};
use anyhow::{bail, Result};
use serde_json::Value;

pub struct SequenceResolver<'a, C: RecipeCatalog + ?Sized> {
    catalog: &'a C,
}

impl<'a, C: RecipeCatalog + ?Sized> SequenceResolver<'a, C> {
    pub const fn new(catalog: &'a C) -> Self {
        Self { catalog }
    }

    pub fn resolve(&self, payload: &Value) -> Result<ResolvedSequence> {
        let on = payload
            .get("on")
            .or_else(|| payload.get("event"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut hops = Vec::new();
        let mut meta = None;
        if let Some(ref event) = on {
            let found = self.catalog.find(event).ok_or_else(|| {
                anyhow::anyhow!(
                    "unknown event `{event}` — try {}",
                    self.catalog.event_names().join(", ")
                )
            })?;
            hops = self.catalog.stage_for(event).unwrap_or_default();
            meta = Some(found);
        }

        if let Some(arr) = payload.get("sequence").and_then(|v| v.as_array()) {
            hops.extend(parse_hops(arr)?);
        }

        if hops.is_empty() {
            bail!(
                "sequence needs `on` ({}) and/or `sequence[]`",
                self.catalog.event_names().join(", ")
            );
        }

        Ok(ResolvedSequence {
            on,
            domain: meta.as_ref().map(|m| m.domain.clone()),
            category: meta.as_ref().map(|m| m.category.clone()),
            next: meta.and_then(|m| m.next_event),
            hops,
        })
    }
}

/// Parse hop descriptors from JSON (shared by injected `sequence[]` and [`crate::application::DynamicCatalog`]).
pub fn parse_hops(arr: &[Value]) -> Result<Vec<SequenceHop>> {
    let mut out = Vec::with_capacity(arr.len());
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
        let foreach = parse_foreach(row.get("foreach"));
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

fn parse_foreach(value: Option<&Value>) -> Option<ForeachSpec> {
    let f = value?;
    let prior_hop = f.get("prior_hop")?.as_str()?.to_string();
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
        prior_hop,
        item_arg,
        item_field,
        max,
    })
}
