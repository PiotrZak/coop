use temporalio_sdk::{Runtime, Worker, WorkerOptions};

use coop_temporal::{
    connect, ContractPipeline, CoopActivities, PrePilotAnalysis, TenantOnboarding, TASK_QUEUE,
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

    // Cloud Run startup probe hits PORT (default 8080); worker itself is a Temporal poller.
    tokio::spawn(async {
        let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
        match tokio::net::TcpListener::bind(format!("0.0.0.0:{port}")).await {
            Ok(listener) => {
                tracing::info!(%port, "health listener ready");
                loop {
                    let _ = listener.accept().await;
                }
            }
            Err(e) => tracing::warn!(error = %e, "health listener bind failed"),
        }
    });

    let runtime = Runtime::from_current_tokio(Default::default())?;
    let client = connect().await?;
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
