//! Coop **domain** layer — pure model, no I/O.
//!
//! - [`rbac`] — Role / Scope / Principal
//! - [`trust`] — AssuranceLevel from AuthN proof (not roles)
//! - [`authz`] — shared AuthorizationRequest / Decision
//! - [`a2a`] — Task, Message
//! - [`fleet`] — Fleet of agents (conversation roles)

pub mod a2a;
pub mod authz;
pub mod fleet;
pub mod rbac;
pub mod trust;

pub use a2a::*;
pub use authz::{
    AuthenticationEvidence, AuthorizationDecision, AuthorizationRequest, AuthorizationVersion,
    DenialReason,
};
pub use fleet::{
    validate_fleet_id, Fleet, FleetAgent, FleetRole, FleetStatus, MemberStatus,
};
pub use rbac::*;
pub use trust::{assurance_relax_enabled, AssuranceLevel, IdentityProof, TrustScore};
