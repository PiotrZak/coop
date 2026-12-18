//! Structured AuthZ audit (PLAN_AUTH_TRUST §6 / §10 — pipeline step 8).

use coop_domain::AuthorizationDecision;

/// Emit an application audit log for an authorization decision.
/// Precise DenialReason + revisions + correlation go here; not a substitute for a durable audit trail.
pub fn audit_decision(event: &str, decision: &AuthorizationDecision) {
    if decision.allowed {
        tracing::info!(
            event,
            allowed = true,
            principal_id = %decision.principal_id,
            agent_id = ?decision.agent_id,
            fleet_id = ?decision.fleet_id,
            fleet_revision = ?decision.fleet_revision,
            identity_revision = ?decision.identity_revision,
            assurance = %decision.assurance.as_str(),
            permissions = ?decision.permissions_checked,
            "authz.decision"
        );
    } else {
        tracing::warn!(
            event,
            allowed = false,
            reason = ?decision.reason.map(|r| r.as_str()),
            principal_id = %decision.principal_id,
            agent_id = ?decision.agent_id,
            fleet_id = ?decision.fleet_id,
            fleet_revision = ?decision.fleet_revision,
            identity_revision = ?decision.identity_revision,
            assurance = %decision.assurance.as_str(),
            permissions = ?decision.permissions_checked,
            "authz.decision"
        );
    }
}
