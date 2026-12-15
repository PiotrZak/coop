//! Outbound port into the Coop bounded context (Identity & Routing).

use crate::domain::{Fleet, RunSequenceArgs, SequenceStageResult};
use crate::error::Result;

/// Port — process BC depends on this, not on HTTP.
/// Implemented by [`crate::adapters::CoopHttpAdapter`] (Adapter).
pub trait CoopGateway: Send + Sync {
    fn base_url(&self) -> &str;
    fn dry_run(&self) -> bool;

    fn load_fleet(&self, fleet_id: &str)
        -> impl std::future::Future<Output = Result<Fleet>> + Send;

    fn run_sequence(
        &self,
        args: RunSequenceArgs,
    ) -> impl std::future::Future<Output = Result<SequenceStageResult>> + Send;
}
