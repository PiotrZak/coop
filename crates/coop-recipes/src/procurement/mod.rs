//! Procurement recipe catalog organized by category.
//!
//! Categories:
//! - [`signals`] — Lindle signal pulls & OCDS market scan
//! - [`capability`] — Full capability journey
//! - [`tenant`] — Multi-MCP tenant scenarios
//! - [`contracts`] — Contract pipeline stages (draft → negotiate → close)

pub mod agents;
pub mod capability;
pub mod contracts;
pub mod events;
pub mod rules;
pub mod signals;
pub mod tenant;

use crate::application::StaticCatalog;
use crate::domain::RecipeDefinition;
use rules::{categories, DOMAIN};

pub use capability::capability_journey;
pub use contracts::{
    contract_pipeline_close, contract_pipeline_draft, contract_pipeline_negotiate,
};
pub use signals::{
    mcp_lindle_pull_core, mcp_lindle_signal_core, mcp_pull_push, risk_renewal_market_scan,
};
pub use tenant::{
    tenant_concentration, tenant_obligation_audit, tenant_renewal_watch, tenant_supplier_risk,
};

/// Declarative procurement recipe table (plug into any [`crate::application::CompositeCatalog`]).
pub const PROCUREMENT_RECIPES: &[RecipeDefinition] = &[
    // ── Signals ────────────────────────────────────────────────────────────
    RecipeDefinition {
        event: events::RISK_RENEWAL_MARKET_SCAN,
        aliases: &["capability.journey.basic"],
        domain: DOMAIN,
        category: categories::SIGNALS,
        next_event: None,
        build: risk_renewal_market_scan,
    },
    // ── Capability ─────────────────────────────────────────────────────────
    RecipeDefinition {
        event: events::CAPABILITY_JOURNEY,
        aliases: &[],
        domain: DOMAIN,
        category: categories::CAPABILITY,
        next_event: None,
        build: capability_journey,
    },
    // ── Tenant scenarios ───────────────────────────────────────────────────
    RecipeDefinition {
        event: events::TENANT_RENEWAL_WATCH,
        aliases: &[],
        domain: DOMAIN,
        category: categories::TENANT_SCENARIO,
        next_event: None,
        build: tenant_renewal_watch,
    },
    RecipeDefinition {
        event: events::TENANT_SUPPLIER_RISK,
        aliases: &[],
        domain: DOMAIN,
        category: categories::TENANT_SCENARIO,
        next_event: None,
        build: tenant_supplier_risk,
    },
    RecipeDefinition {
        event: events::TENANT_CONCENTRATION,
        aliases: &[],
        domain: DOMAIN,
        category: categories::TENANT_SCENARIO,
        next_event: None,
        build: tenant_concentration,
    },
    RecipeDefinition {
        event: events::TENANT_OBLIGATION_AUDIT,
        aliases: &[],
        domain: DOMAIN,
        category: categories::TENANT_SCENARIO,
        next_event: None,
        build: tenant_obligation_audit,
    },
    // ── Contract pipeline ──────────────────────────────────────────────────
    RecipeDefinition {
        event: events::CONTRACT_PIPELINE_DRAFT,
        aliases: &[],
        domain: DOMAIN,
        category: categories::CONTRACT_PIPELINE,
        next_event: Some(events::CONTRACT_PIPELINE_NEGOTIATE),
        build: contract_pipeline_draft,
    },
    RecipeDefinition {
        event: events::CONTRACT_PIPELINE_NEGOTIATE,
        aliases: &[],
        domain: DOMAIN,
        category: categories::CONTRACT_PIPELINE,
        next_event: Some(events::CONTRACT_PIPELINE_CLOSE),
        build: contract_pipeline_negotiate,
    },
    RecipeDefinition {
        event: events::CONTRACT_PIPELINE_CLOSE,
        aliases: &[],
        domain: DOMAIN,
        category: categories::CONTRACT_PIPELINE,
        next_event: None,
        build: contract_pipeline_close,
    },
];

/// Convenience builder returning procurement's [`StaticCatalog`].
pub const fn catalog() -> StaticCatalog<'static> {
    StaticCatalog::new(PROCUREMENT_RECIPES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::RecipeCatalog;

    #[test]
    fn recipes_are_grouped_by_domain_and_category() {
        let cat = catalog();
        assert_eq!(cat.by_domain(DOMAIN).len(), 9);
        assert_eq!(cat.by_category(categories::SIGNALS).len(), 1);
        assert_eq!(cat.by_category(categories::CAPABILITY).len(), 1);
        assert_eq!(cat.by_category(categories::TENANT_SCENARIO).len(), 4);
        assert_eq!(cat.by_category(categories::CONTRACT_PIPELINE).len(), 3);
    }

    #[test]
    fn alias_and_transitions_resolve_declaratively() {
        let cat = catalog();
        assert_eq!(
            cat.category_of("capability.journey.basic").as_deref(),
            Some(categories::SIGNALS)
        );
        assert_eq!(
            cat.domain_of(events::CONTRACT_PIPELINE_DRAFT).as_deref(),
            Some(DOMAIN)
        );
        assert_eq!(
            cat.next_event(events::CONTRACT_PIPELINE_DRAFT).as_deref(),
            Some(events::CONTRACT_PIPELINE_NEGOTIATE)
        );
        assert_eq!(
            cat.next_event(events::CONTRACT_PIPELINE_NEGOTIATE)
                .as_deref(),
            Some(events::CONTRACT_PIPELINE_CLOSE)
        );
        assert_eq!(cat.next_event(events::CONTRACT_PIPELINE_CLOSE), None);
    }

    #[test]
    fn no_flow_aliases() {
        let cat = catalog();
        assert!(cat.stage_for("flow1").is_none());
        assert!(cat.stage_for("flow2a").is_none());
    }
}
