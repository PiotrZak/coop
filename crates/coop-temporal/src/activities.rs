//! Temporal activity adapter — Mediator entry for Coop port calls.
//! Errors: [`crate::error::Error`] → activity via [`.or_activity()`](crate::error::IntoActivityResult).

use temporalio_macros::activities;
use temporalio_sdk::activities::{ActivityContext, ActivityError};

use crate::adapters::CoopHttpAdapter;
use serde_json::Value;

use crate::domain::{Fleet, InvokeSkillArgs, RunSequenceArgs, SequenceStageResult};
use crate::error::IntoActivityResult;
use crate::ports::CoopGateway;

#[derive(Clone)]
pub struct CoopActivities {
    coop: CoopHttpAdapter,
}

impl CoopActivities {
    pub fn from_env() -> Self {
        Self {
            coop: CoopHttpAdapter::from_env(),
        }
    }

    pub fn base_url(&self) -> &str {
        self.coop.base_url()
    }

    pub fn dry_run(&self) -> bool {
        self.coop.dry_run()
    }
}

#[activities]
impl CoopActivities {
    #[activity]
    pub async fn load_fleet(
        self: std::sync::Arc<Self>,
        _ctx: ActivityContext,
        fleet_id: String,
    ) -> Result<Fleet, ActivityError> {
        self.coop.load_fleet(&fleet_id).await.or_activity()
    }

    #[activity]
    pub async fn run_sequence_stage(
        self: std::sync::Arc<Self>,
        _ctx: ActivityContext,
        args: RunSequenceArgs,
    ) -> Result<SequenceStageResult, ActivityError> {
        self.coop.run_sequence(args).await.or_activity()
    }

    #[activity]
    pub async fn invoke_skill(
        self: std::sync::Arc<Self>,
        _ctx: ActivityContext,
        args: InvokeSkillArgs,
    ) -> Result<Value, ActivityError> {
        self.coop.invoke_skill(args).await.or_activity()
    }
}
