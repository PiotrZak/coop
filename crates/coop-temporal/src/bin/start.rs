use clap::Parser;
use serde_json::json;
use temporalio_client::WorkflowStartOptions;

use coop_temporal::{connect, ContractPipeline, ContractPipelineInput, DraftPackage, TASK_QUEUE};

#[derive(Parser, Debug)]
struct Args {
    #[arg(long)]
    run_key: Option<String>,
    #[arg(long, env = "COOP_TENANT_ID", default_value = "tenant-a")]
    tenant: String,
    #[arg(long)]
    fleet_id: String,
    #[arg(long)]
    company: String,
    #[arg(long, default_value = TASK_QUEUE, env = "TEMPORAL_TASK_QUEUE")]
    task_queue: String,
    #[arg(long)]
    wait: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // PLAN_AUTH_TRUST: Process must not bypass Hub policy.
    if !direct_temporal_allowed() {
        anyhow::bail!(
            "Direct Temporal start is disabled. Use POST /fleets/{{id}}/runs on coop-gateway. \
Set COOP_ALLOW_DIRECT_TEMPORAL=1 only for break-glass lab use."
        );
    }
    let args = Args::parse();
    let run_key = args.run_key.unwrap_or_else(|| {
        format!(
            "ctr:demo-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        )
    });
    let input = ContractPipelineInput {
        fleet_id: args.fleet_id.clone(),
        run_key: run_key.clone(),
        company: args.company.clone(),
        contract_id: Some(run_key.clone()),
        tenant_id: Some(args.tenant),
        package: DraftPackage::for_company(&args.company),
        data: json!({}),
        coop_security: None,
    };
    let workflow_id = input.workflow_id();
    let client = connect().await?;
    let handle = client
        .start_workflow(
            ContractPipeline::run,
            input,
            WorkflowStartOptions::new(&args.task_queue, &workflow_id).build(),
        )
        .await?;

    println!(
        "{}",
        json!({
            "started": true,
            "workflowId": workflow_id,
            "fleetId": args.fleet_id,
            "company": args.company,
            "hint": format!(
                "cargo run -p coop-temporal --bin coop-temporal-signal -- --workflow-id {workflow_id} --decision approve --actor operator"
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

fn direct_temporal_allowed() -> bool {
    matches!(
        std::env::var("COOP_ALLOW_DIRECT_TEMPORAL")
            .ok()
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes"
    )
}
