use serde_json::json;
use temporalio_macros::activities;
use temporalio_sdk::activities::{ActivityContext, ActivityError};

use crate::coop::CoopClient;
use crate::types::{FleetSnapshot, RunSequenceArgs, SequenceStageResult};

#[derive(Clone)]
pub struct CoopActivities {
    client: CoopClient,
}

impl CoopActivities {
    pub fn from_env() -> Self {
        Self {
            client: CoopClient::from_env(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.client.base_url
    }

    pub fn dry_run(&self) -> bool {
        self.client.dry_run
    }
}

#[activities]
impl CoopActivities {
    #[activity]
    pub async fn load_fleet(
        self: std::sync::Arc<Self>,
        _ctx: ActivityContext,
        fleet_id: String,
    ) -> Result<FleetSnapshot, ActivityError> {
        let body = self
            .client
            .get_fleet_json(&fleet_id)
            .await
            .map_err(ActivityError::from)?;
        FleetSnapshot::from_json(&fleet_id, &body).map_err(ActivityError::from)
    }

    #[activity]
    pub async fn run_sequence_stage(
        self: std::sync::Arc<Self>,
        _ctx: ActivityContext,
        args: RunSequenceArgs,
    ) -> Result<SequenceStageResult, ActivityError> {
        let dry_run = args.dry_run || self.client.dry_run;
        let mut data = args.data;
        if let (Some(comment), Some(obj)) = (&args.review_comment, data.as_object_mut()) {
            obj.insert("reviewComment".into(), json!(comment));
        }
        let task = self
            .client
            .a2a_send(
                "procurement.sequence",
                "procurement-orchestrator",
                json!({ "on": args.on, "dry_run": dry_run, "data": data }),
            )
            .await
            .map_err(ActivityError::from)?;
        Ok(SequenceStageResult::from_task(&task, dry_run))
    }
}
