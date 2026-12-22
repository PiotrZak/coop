//! Procurement-specific domain metadata, arg-shaping rules, and briefing presets.

use crate::application::BriefingRules;
use crate::domain::{ArgRules, FieldAliasRule, FieldRename};

pub const DOMAIN: &str = "procurement";

pub mod categories {
    pub const SIGNALS: &str = "signals";
    pub const CAPABILITY: &str = "capability";
    pub const TENANT_SCENARIO: &str = "tenant_scenario";
    pub const CONTRACT_PIPELINE: &str = "contract_pipeline";
}

pub fn arg_rules() -> ArgRules {
    ArgRules {
        internal_keys: &["prior_hops", "tenant_id", "tenantId", "tenant"],
        renames: &[FieldRename {
            from: "days_ahead",
            to: "days",
        }],
        required_aliases: &[
            FieldAliasRule {
                field: "vendor_name",
                aliases: &["supplier_name", "name", "title"],
            },
            FieldAliasRule {
                field: "supplier_id",
                aliases: &["id", "supplier_name", "name"],
            },
            FieldAliasRule {
                field: "contract_id",
                aliases: &["id"],
            },
            FieldAliasRule {
                field: "supplier_name",
                aliases: &["vendor_name", "name"],
            },
        ],
    }
}

pub fn briefing_rules() -> BriefingRules {
    BriefingRules {
        name_fields: &["supplier_name", "vendor_name", "name"],
        industry_fields: &["industry", "category", "sector"],
        country_field: "country",
        query_target_key: "query",
        entity_target_key: "supplier_name",
        category_target_key: "category",
        max_query_names: 3,
        item_source_keys: &["item_id", "sku"],
    }
}
