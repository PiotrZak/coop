use std::str::FromStr;

use temporalio_client::{Client, ClientOptions, Connection, ConnectionOptions, Url};
use temporalio_sdk::{Runtime, Worker, WorkerOptions};

use coop_temporal::{
    ContractPipeline, CoopActivities, PrePilotAnalysis, TenantOnboarding, TASK_QUEUE,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let address = std::env::var("TEMPORAL_ADDRESS").unwrap_or_else(|_| "localhost:7233".into());
    let namespace = std::env::var("TEMPORAL_NAMESPACE").unwrap_or_else(|_| "default".into());
    let task_queue = std::env::var("TEMPORAL_TASK_QUEUE").unwrap_or_else(|_| TASK_QUEUE.into());
    let activities = CoopActivities::from_env();

    tracing::info!(
        %address, %namespace, %task_queue,
        coop = %activities.base_url(),
        dry_run = activities.dry_run(),
        "coop-temporal worker starting"
    );

    let url = if address.starts_with("http") {
        address
    } else {
        format!("http://{address}")
    };
    let runtime = Runtime::from_current_tokio(Default::default())?;
    let connection =
        Connection::connect(ConnectionOptions::new(Url::from_str(&url)?).build()).await?;
    let client = Client::new(connection, ClientOptions::new(namespace).build())?;
    let opts = WorkerOptions::new(task_queue)
        .register_activities(activities)
        .register_workflow::<ContractPipeline>()?
        .register_workflow::<TenantOnboarding>()?
        .register_workflow::<PrePilotAnalysis>()?
        .build();
    let mut worker = Worker::new(&runtime, client, opts)?;
    let shutdown = worker.shutdown_handle();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        shutdown();
    });
    worker.run().await?;
    Ok(())
}
