//! Narrow, object-safe domain ports (Interface Segregation + Dependency Inversion).

use crate::domain::outcome::HopQuality;
use crate::domain::sequence::{RecipeMeta, SequenceHop};
use serde_json::Value;

/// Object-safe catalog of workflow recipes (static, dynamic, or composite).
pub trait RecipeCatalog: Send + Sync {
    fn find(&self, event: &str) -> Option<RecipeMeta>;
    fn stage_for(&self, event: &str) -> Option<Vec<SequenceHop>>;
    fn event_names(&self) -> Vec<String>;
    fn by_domain(&self, domain: &str) -> Vec<RecipeMeta>;
    fn by_category(&self, category: &str) -> Vec<RecipeMeta>;

    fn next_event(&self, event: &str) -> Option<String> {
        self.find(event).and_then(|meta| meta.next_event)
    }

    fn domain_of(&self, event: &str) -> Option<String> {
        self.find(event).map(|meta| meta.domain)
    }

    fn category_of(&self, event: &str) -> Option<String> {
        self.find(event).map(|meta| meta.category)
    }
}

/// Resolves country codes/labels into canonical names.
pub trait CountryResolver: Send + Sync {
    fn alias(&self, raw: &str) -> Option<String>;

    fn normalize(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.alias(trimmed).or_else(|| {
            if trimmed.eq_ignore_ascii_case("XX") {
                None
            } else if trimmed.len() == 2 && trimmed.chars().all(|ch| ch.is_ascii_alphabetic()) {
                Some(trimmed.to_ascii_uppercase())
            } else {
                Some(trimmed.to_string())
            }
        })
    }
}

/// Strips legal-form suffixes or normalizes entity names for fallback queries.
pub trait NameNormalizer: Send + Sync {
    fn short_name(&self, name: &str) -> Option<String>;
}

/// Extracts structured payloads and row arrays from opaque hop envelopes.
pub trait PayloadExtractor: Send + Sync {
    fn tool_payload(&self, hop: &Value) -> Option<Value>;
    fn data_items(&self, payload: &Value) -> Vec<Value>;
    fn coverage_countries(&self, payload: &Value) -> Vec<String>;
}

/// Classifies a hop payload's truthfulness/quality.
pub trait PayloadClassifier: Send + Sync {
    fn classify(&self, skill: &str, payload: &Value) -> HopQuality;
}

pub fn normalize_event(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}
