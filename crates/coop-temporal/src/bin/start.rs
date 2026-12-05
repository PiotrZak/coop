use std::str::FromStr;

use clap::Parser;
use serde_json::json;
use temporalio_client::{
    Client, ClientOptions, Connection, ConnectionOptions, Url, WorkflowStartOptions,
};

use coop_temporal::{ContractPipeline, ContractPipelineInput, TASK_QUEUE};

#[derive(Parser, Debug)]
#[command(about = "Start ContractPipeline draft workflow")]
struct Args {
    #[arg(long, default_value = "procurement", env = "COOP_FLEET_ID")]
    fleet: String,
    #[arg(long)]
    run_key: Option<String>,
    #[arg(long, env = "COOP_TENANT_ID", default_value = "tenant-a")]
    tenant: String,
    #[arg(long, default_value = "BuyerCo")]
    buyer: String,
    #[arg(long, default_value = "VendorCo")]
    vendor: String,
    #[arg(long, default_value = "Pilot spend analytics")]
    purpose: String,
    #[arg(long, default_value = "localhost:7233", env = "TEMPORAL_ADDRESS")]
    temporal: String,
    #[arg(long, default_value = "default", env = "TEMPORAL_NAMESPACE")]
    namespace: String,
    #[arg(long, default_value = TASK_QUEUE, env = "TEMPORAL_TASK_QUEUE")]
    task_queue: String,
    #[arg(long)]
    wait: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let run_key = args
        .run_key
        .unwrap_or_else(|| format!("ctr:demo-{}", millis()));
    let input = ContractPipelineInput {
        fleet_id: args.fleet,
        run_key: run_key.clone(),
        contract_id: Some(run_key.clone()),
        tenant_id: Some(args.tenant),
        data: json!({
            "recordCount": 50000,
            "dataBytes": 12000000,
            "dataCategories": ["commercial", "contact"],
            "counterpartyA": args.buyer,
            "counterpartyB": args.vendor,
            "purpose": args.purpose,
        }),
    };
    let workflow_id = input.workflow_id();

    let client = connect(&args.temporal, &args.namespace).await?;
    let handle = client
        .start_workflow(
            ContractPipeline::run,
            input,
            WorkflowStartOptions::new(&args.task_queue, &workflow_id).build(),
        )
        .await?;

    println!(
        "{}",
        serde_json::json!({
            "started": true,
            "workflowId": workflow_id,
            "signal": "GateDecision",
            "awaitGate": "human.review_drafts",
            "hint": format!(
                "cargo run -p coop-temporal --bin coop-temporal-signal -- --workflow-id {workflow_id} --decision approve --actor agent-a"
            ),
        })
    );

    if args.wait {
        let result: coop_temporal::ContractPipelineResult = handle
            .get_result(temporalio_client::WorkflowGetResultOptions::default())
            .await?;
        println!("{}", serde_json::to_string_pretty(&result)?);
    }

    Ok(())
}

async fn connect(address: &str, namespace: &str) -> anyhow::Result<Client> {
    let url = if address.starts_with("http://") || address.starts_with("https://") {
        address.to_string()
    } else {
        format!("http://{address}")
    };
    let connection = Connection::connect(ConnectionOptions::new(Url::from_str(&url)?).build()).await?;
    Ok(Client::new(
        connection,
        ClientOptions::new(namespace.to_string()).build(),
    )?)
}

fn millis() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
