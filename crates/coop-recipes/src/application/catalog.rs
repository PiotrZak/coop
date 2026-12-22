//! Reusable workflow-agnostic catalog implementations (`Static`, `Dynamic`, `Composite`).

use crate::application::resolver::parse_hops;
use crate::domain::{
    normalize_event, RecipeCatalog, RecipeDefinition, RecipeMeta, RecipeSpec, SequenceHop,
};
use anyhow::{bail, Result};
use serde_json::Value;

/// Zero-allocation [`RecipeCatalog`] backed by a static slice of [`RecipeDefinition`]s.
#[derive(Clone, Copy, Debug)]
pub struct StaticCatalog<'a> {
    recipes: &'a [RecipeDefinition],
}

impl<'a> StaticCatalog<'a> {
    pub const fn new(recipes: &'a [RecipeDefinition]) -> Self {
        Self { recipes }
    }
}

impl RecipeCatalog for StaticCatalog<'_> {
    fn find(&self, event: &str) -> Option<RecipeMeta> {
        let normalized = normalize_event(event);
        self.recipes
            .iter()
            .find(|def| def.matches(&normalized))
            .map(RecipeDefinition::meta)
    }

    fn stage_for(&self, event: &str) -> Option<Vec<SequenceHop>> {
        let normalized = normalize_event(event);
        self.recipes
            .iter()
            .find(|def| def.matches(&normalized))
            .map(RecipeDefinition::hops)
    }

    fn event_names(&self) -> Vec<String> {
        self.recipes
            .iter()
            .map(|def| def.event.to_string())
            .collect()
    }

    fn by_domain(&self, domain: &str) -> Vec<RecipeMeta> {
        let target = normalize_event(domain);
        self.recipes
            .iter()
            .filter(|def| def.domain.eq_ignore_ascii_case(&target))
            .map(RecipeDefinition::meta)
            .collect()
    }

    fn by_category(&self, category: &str) -> Vec<RecipeMeta> {
        let target = normalize_event(category);
        self.recipes
            .iter()
            .filter(|def| def.category.eq_ignore_ascii_case(&target))
            .map(RecipeDefinition::meta)
            .collect()
    }
}

/// Runtime-extensible [`RecipeCatalog`] for custom or config/JSON-loaded workflows.
#[derive(Clone, Debug, Default)]
pub struct DynamicCatalog {
    recipes: Vec<RecipeSpec>,
}

impl DynamicCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, spec: RecipeSpec) -> Result<()> {
        if spec.event.trim().is_empty() {
            bail!("recipe event cannot be empty");
        }
        if spec.hops.is_empty() {
            bail!("recipe `{}` must define at least one hop", spec.event);
        }
        self.recipes.push(spec);
        Ok(())
    }

    /// Load a JSON array of workflow recipe objects:
    /// `[{"event": "...", "domain": "...", "category": "...", "aliases": [...], "next_event": "...", "hops": [...]}]`
    pub fn from_json(value: &Value) -> Result<Self> {
        let items = value
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("dynamic recipes JSON must be an array"))?;
        let mut catalog = Self::new();
        for (idx, row) in items.iter().enumerate() {
            let event = row
                .get("event")
                .or_else(|| row.get("on"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("recipes[{idx}] missing event"))?
                .to_string();
            let domain = row
                .get("domain")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("custom")
                .to_string();
            let category = row
                .get("category")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("default")
                .to_string();
            let aliases = row
                .get("aliases")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let next_event = row
                .get("next_event")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let raw_hops = row
                .get("hops")
                .or_else(|| row.get("sequence"))
                .and_then(|v| v.as_array())
                .ok_or_else(|| anyhow::anyhow!("recipes[{idx}] missing hops[]"))?;
            let hops = parse_hops(raw_hops)?;
            catalog.register(RecipeSpec {
                event,
                aliases,
                domain,
                category,
                next_event,
                hops,
            })?;
        }
        Ok(catalog)
    }
}

impl RecipeCatalog for DynamicCatalog {
    fn find(&self, event: &str) -> Option<RecipeMeta> {
        let normalized = normalize_event(event);
        self.recipes
            .iter()
            .find(|spec| spec.matches(&normalized))
            .map(RecipeSpec::meta)
    }

    fn stage_for(&self, event: &str) -> Option<Vec<SequenceHop>> {
        let normalized = normalize_event(event);
        self.recipes
            .iter()
            .find(|spec| spec.matches(&normalized))
            .map(|spec| spec.hops.clone())
    }

    fn event_names(&self) -> Vec<String> {
        self.recipes.iter().map(|spec| spec.event.clone()).collect()
    }

    fn by_domain(&self, domain: &str) -> Vec<RecipeMeta> {
        let target = normalize_event(domain);
        self.recipes
            .iter()
            .filter(|spec| spec.domain.eq_ignore_ascii_case(&target))
            .map(RecipeSpec::meta)
            .collect()
    }

    fn by_category(&self, category: &str) -> Vec<RecipeMeta> {
        let target = normalize_event(category);
        self.recipes
            .iter()
            .filter(|spec| spec.category.eq_ignore_ascii_case(&target))
            .map(RecipeSpec::meta)
            .collect()
    }
}

/// Composes multiple [`RecipeCatalog`]s so new workflow domains plug in without edits.
pub struct CompositeCatalog<'a> {
    catalogs: Vec<&'a dyn RecipeCatalog>,
}

impl<'a> CompositeCatalog<'a> {
    pub fn new(catalogs: Vec<&'a dyn RecipeCatalog>) -> Self {
        Self { catalogs }
    }

    pub fn push(&mut self, catalog: &'a dyn RecipeCatalog) {
        self.catalogs.push(catalog);
    }
}

impl RecipeCatalog for CompositeCatalog<'_> {
    fn find(&self, event: &str) -> Option<RecipeMeta> {
        self.catalogs.iter().find_map(|cat| cat.find(event))
    }

    fn stage_for(&self, event: &str) -> Option<Vec<SequenceHop>> {
        self.catalogs.iter().find_map(|cat| cat.stage_for(event))
    }

    fn event_names(&self) -> Vec<String> {
        self.catalogs
            .iter()
            .flat_map(|cat| cat.event_names())
            .collect()
    }

    fn by_domain(&self, domain: &str) -> Vec<RecipeMeta> {
        self.catalogs
            .iter()
            .flat_map(|cat| cat.by_domain(domain))
            .collect()
    }

    fn by_category(&self, category: &str) -> Vec<RecipeMeta> {
        self.catalogs
            .iter()
            .flat_map(|cat| cat.by_category(category))
            .collect()
    }
}
