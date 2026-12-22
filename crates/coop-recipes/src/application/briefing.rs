//! Workflow-agnostic prior-hop briefing engine.
//!
//! Uses [`BriefingRules`] and domain ports ([`PayloadExtractor`], [`CountryResolver`])
//! so any workflow domain can configure its own field names and target keys.

use crate::domain::{CountryResolver, PayloadExtractor};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Configurable field mappings used to extract facts from prior hop items
/// and populate unset arguments on downstream tools.
#[derive(Clone, Debug)]
pub struct BriefingRules {
    pub name_fields: &'static [&'static str],
    pub industry_fields: &'static [&'static str],
    pub country_field: &'static str,
    pub query_target_key: &'static str,
    pub entity_target_key: &'static str,
    pub category_target_key: &'static str,
    pub max_query_names: usize,
    pub item_source_keys: &'static [&'static str],
}

impl Default for BriefingRules {
    fn default() -> Self {
        Self {
            name_fields: &["name", "title"],
            industry_fields: &["category", "sector"],
            country_field: "country",
            query_target_key: "query",
            entity_target_key: "name",
            category_target_key: "category",
            max_query_names: 3,
            item_source_keys: &["item_id"],
        }
    }
}

struct PriorFacts {
    query: Option<String>,
    entity_name: Option<String>,
    country: Option<String>,
    industry: Option<String>,
}

/// Application service depending solely on [`PayloadExtractor`] and [`CountryResolver`].
pub struct BriefingEngine<'a, E: PayloadExtractor, C: CountryResolver> {
    extractor: &'a E,
    countries: &'a C,
    rules: BriefingRules,
}

impl<'a, E: PayloadExtractor, C: CountryResolver> BriefingEngine<'a, E, C> {
    pub fn new(extractor: &'a E, countries: &'a C) -> Self {
        Self::with_rules(extractor, countries, BriefingRules::default())
    }

    pub const fn with_rules(extractor: &'a E, countries: &'a C, rules: BriefingRules) -> Self {
        Self {
            extractor,
            countries,
            rules,
        }
    }

    pub fn prior_items(&self, prior: &[Value]) -> Vec<Value> {
        prior
            .iter()
            .filter_map(|hop| self.extractor.tool_payload(hop))
            .flat_map(|payload| self.extractor.data_items(&payload))
            .collect()
    }

    pub fn join_names_from_prior(&self, prior: &[Value]) -> Option<String> {
        self.query_from_items(&self.prior_items(prior))
    }

    pub fn dominant_country_from_prior(&self, prior: &[Value]) -> Option<String> {
        self.country_from_items(&self.prior_items(prior))
    }

    pub fn primary_category_from_prior(&self, prior: &[Value]) -> Option<String> {
        self.extract_facts(prior).industry
    }

    pub fn covered_country_name(&self, country: &str, prior: &[Value]) -> Option<String> {
        let covered: Vec<String> = prior
            .iter()
            .filter_map(|hop| self.extractor.tool_payload(hop))
            .flat_map(|payload| self.extractor.coverage_countries(&payload))
            .collect();
        let candidates = [
            nonempty(country).map(str::to_string),
            self.countries.alias(country),
            self.countries.normalize(country),
        ];
        if covered.is_empty() {
            return candidates.into_iter().flatten().find(|s| !s.is_empty());
        }
        for candidate in candidates.into_iter().flatten() {
            if let Some(hit) = covered
                .iter()
                .find(|name| name.eq_ignore_ascii_case(&candidate))
            {
                return Some(hit.clone());
            }
        }
        None
    }

    pub fn country_for_entity(&self, name: &str, prior: &[Value]) -> Option<String> {
        self.find_entity(name, prior)
            .and_then(|item| self.item_country(&item))
    }

    pub fn category_for_entity(&self, name: &str, prior: &[Value]) -> Option<String> {
        self.find_entity(name, prior)
            .and_then(|item| self.item_industry(&item))
    }

    pub fn fallback_category_query(
        &self,
        item: Option<&Value>,
        prior: &[Value],
        current_query: Option<&str>,
    ) -> Option<String> {
        let category = item
            .and_then(|row| self.item_industry(row))
            .or_else(|| self.primary_category_from_prior(prior))?;
        if current_query.is_some_and(|q| q.eq_ignore_ascii_case(&category)) {
            None
        } else {
            Some(category)
        }
    }

    pub fn apply(&self, keys: &[String], args: &mut Value, prior: &[Value]) {
        if prior.is_empty() || keys.is_empty() {
            return;
        }
        let Some(map) = args.as_object_mut() else {
            return;
        };

        let query_key = self.rules.query_target_key;
        let entity_key = self.rules.entity_target_key;
        let category_key = self.rules.category_target_key;

        let is_item_source = self
            .rules
            .item_source_keys
            .iter()
            .any(|k| accepts(keys, k));
        let is_category_only = accepts(keys, category_key) && !accepts(keys, query_key);
        let already_scoped = has_nonempty(map, category_key) || has_nonempty(map, query_key);
        if already_scoped && (is_item_source || is_category_only) {
            return;
        }

        let facts = self.extract_facts(prior);
        if accepts(keys, query_key) {
            let query = if is_item_source {
                facts.industry.as_deref()
            } else {
                facts.query.as_deref()
            };
            fill_empty(map, query_key, query);
        }
        if accepts(keys, self.rules.country_field) {
            fill_empty(map, self.rules.country_field, facts.country.as_deref());
        }
        if accepts(keys, entity_key) {
            fill_empty(map, entity_key, facts.entity_name.as_deref());
        }
        if is_category_only {
            fill_empty(map, category_key, facts.industry.as_deref());
        }
    }

    fn extract_facts(&self, prior: &[Value]) -> PriorFacts {
        let items = self.prior_items(prior);
        PriorFacts {
            query: self.query_from_items(&items),
            entity_name: items.iter().find_map(|item| self.item_name(item)),
            country: self.country_from_items(&items),
            industry: items.iter().find_map(|item| self.item_industry(item)),
        }
    }

    fn find_entity(&self, name: &str, prior: &[Value]) -> Option<Value> {
        self.prior_items(prior).into_iter().find(|item| {
            self.item_name(item)
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
    }

    fn item_name(&self, item: &Value) -> Option<String> {
        first_field(item, self.rules.name_fields)
    }

    fn item_industry(&self, item: &Value) -> Option<String> {
        first_field(item, self.rules.industry_fields)
    }

    fn item_country(&self, item: &Value) -> Option<String> {
        let raw = item.get(self.rules.country_field).and_then(nonempty_str)?;
        self.countries.normalize(raw)
    }

    fn query_from_items(&self, items: &[Value]) -> Option<String> {
        let names = unique_take(
            items.iter().filter_map(|item| self.item_name(item)),
            self.rules.max_query_names,
        );
        if names.is_empty() {
            None
        } else {
            Some(names.join(" "))
        }
    }

    fn country_from_items(&self, items: &[Value]) -> Option<String> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for item in items {
            if let Some(country) = self.item_country(item) {
                *counts.entry(country).or_insert(0) += 1;
            }
        }
        counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(country, _)| country)
    }
}

fn nonempty(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn nonempty_str(v: &Value) -> Option<&str> {
    v.as_str().and_then(nonempty)
}

fn first_field(item: &Value, fields: &[&str]) -> Option<String> {
    fields
        .iter()
        .find_map(|key| item.get(*key).and_then(nonempty_str).map(str::to_string))
}

fn unique_take(values: impl Iterator<Item = String>, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        if out.iter().any(|seen| seen == &value) {
            continue;
        }
        out.push(value);
        if out.len() == max {
            break;
        }
    }
    out
}

fn has_nonempty(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).and_then(nonempty_str).is_some()
}

fn accepts(keys: &[String], key: &str) -> bool {
    keys.iter().any(|k| k == key)
}

fn fill_empty(map: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    if has_nonempty(map, key) {
        return;
    }
    if let Some(value) = value {
        map.insert(key.into(), json!(value));
    }
}
