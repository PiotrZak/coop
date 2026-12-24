//! Procurement domain event identifiers.

/// Capability journey (first signals / pilot hops).
pub const CAPABILITY_JOURNEY: &str = "capability.journey";
/// Risk & renewal market scan: Lindle signals → Pipeworx tenders per risky supplier.
pub const RISK_RENEWAL_MARKET_SCAN: &str = "risk.renewal.market_scan";
/// Renewals → market alternatives → policy RFQ / budget → sandbox RFQ.
pub const TENANT_RENEWAL_WATCH: &str = "tenant.renewal_watch";
/// Tenant risk → enterprise risk/policy → SRM scorecard → OCDS tenders.
pub const TENANT_SUPPLIER_RISK: &str = "tenant.supplier_risk";
/// Concentration → OCDS coverage/search → enterprise + Zavora spend.
pub const TENANT_CONCENTRATION: &str = "tenant.concentration";
/// Contract/invoice/obligation audit → policy search → Zavora spend.
pub const TENANT_OBLIGATION_AUDIT: &str = "tenant.obligation_audit";
/// Contract pipeline — MSA/DPA drafts + human review.
pub const CONTRACT_PIPELINE_DRAFT: &str = "contract.pipeline.draft";
/// Contract pipeline — negotiate after drafts approved.
pub const CONTRACT_PIPELINE_NEGOTIATE: &str = "contract.pipeline.negotiate";
/// Contract pipeline — risk/compliance votes + legal/signature gates.
pub const CONTRACT_PIPELINE_CLOSE: &str = "contract.pipeline.close";

pub fn all() -> &'static [&'static str] {
    &[
        CAPABILITY_JOURNEY,
        RISK_RENEWAL_MARKET_SCAN,
        TENANT_RENEWAL_WATCH,
        TENANT_SUPPLIER_RISK,
        TENANT_CONCENTRATION,
        TENANT_OBLIGATION_AUDIT,
        CONTRACT_PIPELINE_DRAFT,
        CONTRACT_PIPELINE_NEGOTIATE,
        CONTRACT_PIPELINE_CLOSE,
    ]
}
