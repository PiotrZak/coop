//! Temporal activities — thin adapters over Coop client + domain parsers.

use serde_json::json;
use temporalio_macros::activities;
use temporalio_sdk::activities::{ActivityContext, ActivityError};

use crate::config::CoopConfig;
use crate::coop_client::CoopClient;
use crate::fleet;
use crate::sequence;
use crate::types::{FleetSnapshot, RunSequenceArgs, SequenceStageResult};

#[derive(Clone)]
pub struct CoopActivities {
    client: CoopClient,
    dry_run: bool,
}

impl CoopActivities {
    pub fn from_env() -> Self {
        Self::new(CoopConfig::from_env())
    }

    pub fn new(config: CoopConfig) -> Self {
        Self {
            client: CoopClient::new(&config),
            dry_run: config.dry_run,
        }
    }

    pub fn base_url(&self) -> &str {
        self.client.base_url()
    }

    pub fn dry_run(&self) -> bool {
        self.dry_run
    }
}

#[activities]
impl CoopActivities {
    /// `GET /fleets/{id}` — require roster with speakers + system orchestrator.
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
        fleet::parse_fleet(&fleet_id, &body).map_err(ActivityError::from)
    }

    /// Run one journey stage via in-hub `procurement.sequence` (hop tables from `journey.rs`).
    #[activity]
    pub async fn run_sequence_stage(
        self: std::sync::Arc<Self>,
        _ctx: ActivityContext,
        args: RunSequenceArgs,
    ) -> Result<SequenceStageResult, ActivityError> {
        let dry_run = args.dry_run || self.dry_run;
        let mut data = args.data;
        if let Some(comment) = &args.review_comment {
            if let Some(obj) = data.as_object_mut() {
                obj.insert("reviewComment".into(), json!(comment));
            }
        }

        let task = self
            .client
            .a2a_send(
                "procurement.sequence",
                "procurement-orchestrator",
                json!({
                    "on": args.on,
                    "dry_run": dry_run,
                    "data": data,
                }),
            )
            .await
            .map_err(ActivityError::from)?;

        let stage = sequence::extract_sequence_payload(&task);
        Ok(sequence::parse_stage(&stage, dry_run))
    }
}
