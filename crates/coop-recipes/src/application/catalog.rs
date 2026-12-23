//! Zero-allocation static workflow recipe catalog.

use crate::domain::{normalize_event, RecipeDefinition, RecipeMeta, SequenceHop};

/// Static slice-backed catalog of [`RecipeDefinition`]s.
#[derive(Clone, Copy, Debug)]
pub struct StaticCatalog<'a> {
    recipes: &'a [RecipeDefinition],
}

impl<'a> StaticCatalog<'a> {
    pub const fn new(recipes: &'a [RecipeDefinition]) -> Self {
        Self { recipes }
    }

    pub fn find(&self, event: &str) -> Option<RecipeMeta> {
        let normalized = normalize_event(event);
        self.recipes
            .iter()
            .find(|def| def.matches(&normalized))
            .map(RecipeDefinition::meta)
    }

    pub fn stage_for(&self, event: &str) -> Option<Vec<SequenceHop>> {
        let normalized = normalize_event(event);
        self.recipes
            .iter()
            .find(|def| def.matches(&normalized))
            .map(RecipeDefinition::hops)
    }

    pub fn event_names(&self) -> Vec<String> {
        self.recipes
            .iter()
            .map(|def| def.event.to_string())
            .collect()
    }

    pub fn by_domain(&self, domain: &str) -> Vec<RecipeMeta> {
        let target = normalize_event(domain);
        self.recipes
            .iter()
            .filter(|def| def.domain.eq_ignore_ascii_case(&target))
            .map(RecipeDefinition::meta)
            .collect()
    }

    pub fn by_category(&self, category: &str) -> Vec<RecipeMeta> {
        let target = normalize_event(category);
        self.recipes
            .iter()
            .filter(|def| def.category.eq_ignore_ascii_case(&target))
            .map(RecipeDefinition::meta)
            .collect()
    }

    pub fn next_event(&self, event: &str) -> Option<String> {
        self.find(event).and_then(|meta| meta.next_event)
    }

    pub fn domain_of(&self, event: &str) -> Option<String> {
        self.find(event).map(|meta| meta.domain)
    }

    pub fn category_of(&self, event: &str) -> Option<String> {
        self.find(event).map(|meta| meta.category)
    }
}
