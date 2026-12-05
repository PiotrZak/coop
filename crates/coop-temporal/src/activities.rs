//! Temporal activity adapter — Mediator entry for Coop port calls.

use temporalio_macros::activities;
use temporalio_sdk::activities::{ActivityContext, ActivityError};

use crate::adapters::CoopHttpAdapter;
use crate::domain::{Fleet, RunSequenceArgs, SequenceStageResult};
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
        self.coop
            .load_fleet(&fleet_id)
            .await
            .map_err(ActivityError::from)
    }

    #[activity]
    pub async fn run_sequence_stage(
        self: std::sync::Arc<Self>,
        _ctx: ActivityContext,
        args: RunSequenceArgs,
    ) -> Result<SequenceStageResult, ActivityError> {
        self.coop
            .run_sequence(args)
            .await
            .map_err(ActivityError::from)
    }
}
