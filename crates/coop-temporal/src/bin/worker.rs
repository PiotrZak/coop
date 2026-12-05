use std::str::FromStr;

use temporalio_client::{Client, ClientOptions, Connection, ConnectionOptions, Url};
use temporalio_sdk::{Runtime, Worker, WorkerOptions};

use coop_temporal::config::TemporalConfig;
use coop_temporal::{CoopActivities, ContractPipeline, TASK_QUEUE};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let temporal = TemporalConfig::from_env(TASK_QUEUE);
    let activities = CoopActivities::from_env();

    tracing::info!(
        address = %temporal.address,
        namespace = %temporal.namespace,
        task_queue = %temporal.task_queue,
        coop = %activities.base_url(),
        dry_run = activities.dry_run(),
        "coop-temporal worker starting"
    );

    let runtime = Runtime::from_current_tokio(Default::default())?;
    let connection =
        Connection::connect(ConnectionOptions::new(Url::from_str(&temporal.http_url())?).build())
            .await?;
    let client = Client::new(
        connection,
        ClientOptions::new(temporal.namespace).build(),
    )?;

    let worker_options = WorkerOptions::new(temporal.task_queue)
        .register_activities(activities)
        .register_workflow::<ContractPipeline>()?
        .build();

    let mut worker = Worker::new(&runtime, client, worker_options)?;
    let shutdown = worker.shutdown_handle();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        shutdown();
    });

    worker.run().await?;
    Ok(())
}
