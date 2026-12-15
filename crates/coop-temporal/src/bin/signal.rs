use std::str::FromStr;

use clap::Parser;
use temporalio_client::{
    Client, ClientOptions, Connection, ConnectionOptions, Url, WorkflowGetResultOptions,
    WorkflowSignalOptions,
};

use coop_temporal::workflows::ContractPipeline;
use coop_temporal::{ContractPipelineResult, GateDecision, GateDecisionKind};

#[derive(Parser, Debug)]
#[command(about = "Signal GateDecision on ContractPipeline")]
struct Args {
    #[arg(long)]
    workflow_id: String,
    #[arg(long, default_value = "approve")]
    decision: String,
    #[arg(long, default_value = "agent-a")]
    actor: String,
    #[arg(long, default_value = "human.review_drafts")]
    gate_id: String,
    #[arg(long)]
    comment: Option<String>,
    #[arg(long, default_value = "localhost:7233", env = "TEMPORAL_ADDRESS")]
    temporal: String,
    #[arg(long, default_value = "default", env = "TEMPORAL_NAMESPACE")]
    namespace: String,
    #[arg(long)]
    wait: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let decision = match args.decision.to_ascii_lowercase().as_str() {
        "approve" => GateDecisionKind::Approve,
        "reject" => GateDecisionKind::Reject,
        "changes" => GateDecisionKind::Changes,
        other => anyhow::bail!("--decision must be approve|reject|changes, got {other}"),
    };
    let payload = GateDecision {
        gate_id: args.gate_id,
        decision,
        actor: args.actor,
        comment: args.comment,
    };

    let url = if args.temporal.starts_with("http://") || args.temporal.starts_with("https://") {
        Url::from_str(&args.temporal)?
    } else {
        Url::from_str(&format!("http://{}", args.temporal))?
    };
    let connection = Connection::connect(ConnectionOptions::new(url).build()).await?;
    let client = Client::new(connection, ClientOptions::new(args.namespace).build())?;
    let handle = client.get_workflow_handle::<ContractPipeline>(&args.workflow_id);

    handle
        .signal(
            ContractPipeline::gate_decision,
            payload.clone(),
            WorkflowSignalOptions::default(),
        )
        .await?;

    println!(
        "{}",
        serde_json::json!({
            "signaled": true,
            "workflowId": args.workflow_id,
            "payload": payload,
        })
    );

    if args.wait {
        let result: ContractPipelineResult = handle
            .get_result(WorkflowGetResultOptions::default())
            .await?;
        println!("{}", serde_json::to_string_pretty(&result)?);
    }

    Ok(())
}
