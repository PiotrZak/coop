//! Generic sequence value objects and workflow recipe descriptors.

/// Default upper bound for `foreach` fan-out expansion.
pub const FOREACH_CAP: usize = 10;

pub fn normalize_event(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

/// Fan-out specification: execute a hop once per item extracted from a prior hop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeachSpec {
    /// Prior hop id (e.g. `1.fetch`).
    pub prior_hop: String,
    /// Argument name populated on each child invocation.
    pub item_arg: String,
    /// Field name extracted from each item in the prior hop payload.
    pub item_field: String,
    /// Maximum expanded items (clamped to [`FOREACH_CAP`]).
    pub max: usize,
}

/// Opaque command dispatched to an adapter or human gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceHop {
    pub id: String,
    pub target_agent: String,
    pub skill: String,
    pub human_gate: bool,
    pub foreach: Option<ForeachSpec>,
    pub write: bool,
}

impl SequenceHop {
    pub fn cmd(
        id: impl Into<String>,
        target_agent: impl Into<String>,
        skill: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            target_agent: target_agent.into(),
            skill: skill.into(),
            human_gate: false,
            foreach: None,
            write: false,
        }
    }

    pub fn write_cmd(
        id: impl Into<String>,
        target_agent: impl Into<String>,
        skill: impl Into<String>,
    ) -> Self {
        Self::cmd(id, target_agent, skill).as_write()
    }

    pub fn foreach(
        id: impl Into<String>,
        target_agent: impl Into<String>,
        skill: impl Into<String>,
        prior_hop: impl Into<String>,
        item_arg: impl Into<String>,
        item_field: impl Into<String>,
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

    pub fn gate(id: impl Into<String>, skill: impl Into<String>) -> Self {
        Self::gate_for(id, "human", skill)
    }

    pub fn gate_for(
        id: impl Into<String>,
        target_agent: impl Into<String>,
        skill: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            target_agent: target_agent.into(),
            skill: skill.into(),
            human_gate: true,
            foreach: None,
            write: false,
        }
    }

    pub fn as_write(mut self) -> Self {
        self.write = true;
        self
    }

    pub fn with_max(mut self, max: usize) -> Self {
        if let Some(ref mut spec) = self.foreach {
            spec.max = max.min(FOREACH_CAP);
        }
        self
    }
}

/// Uniform metadata returned by static, dynamic, and composite catalogs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeMeta {
    pub event: String,
    pub domain: String,
    pub category: String,
    pub next_event: Option<String>,
}

/// Static compile-time recipe descriptor for built-in workflow modules.
#[derive(Clone, Copy, Debug)]
pub struct RecipeDefinition {
    pub event: &'static str,
    pub aliases: &'static [&'static str],
    pub domain: &'static str,
    pub category: &'static str,
    pub next_event: Option<&'static str>,
    pub build: fn() -> Vec<SequenceHop>,
}

impl RecipeDefinition {
    pub fn matches(&self, normalized_event: &str) -> bool {
        self.event == normalized_event || self.aliases.contains(&normalized_event)
    }

    pub fn meta(&self) -> RecipeMeta {
        RecipeMeta {
            event: self.event.to_string(),
            domain: self.domain.to_string(),
            category: self.category.to_string(),
            next_event: self.next_event.map(str::to_string),
        }
    }

    pub fn hops(&self) -> Vec<SequenceHop> {
        (self.build)()
    }
}

/// Owned runtime recipe specification (for dynamic/JSON/config-loaded workflows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeSpec {
    pub event: String,
    pub aliases: Vec<String>,
    pub domain: String,
    pub category: String,
    pub next_event: Option<String>,
    pub hops: Vec<SequenceHop>,
}

impl RecipeSpec {
    pub fn matches(&self, normalized_event: &str) -> bool {
        self.event.eq_ignore_ascii_case(normalized_event)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(normalized_event))
    }

    pub fn meta(&self) -> RecipeMeta {
        RecipeMeta {
            event: self.event.clone(),
            domain: self.domain.clone(),
            category: self.category.clone(),
            next_event: self.next_event.clone(),
        }
    }
}

/// Result of resolving an event plus any caller-injected hops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSequence {
    pub on: Option<String>,
    pub domain: Option<String>,
    pub category: Option<String>,
    pub next: Option<String>,
    pub hops: Vec<SequenceHop>,
}
