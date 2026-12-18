//! Demo client: hub `message/send` with a generic skill.

use anyhow::Result;
use clap::Parser;
use coop_a2a::client::A2aClient;
use coop_a2a::models::{Message, Part};
use serde_json::json;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
struct Args {
    #[arg(long, default_value = "http://127.0.0.1:7090")]
    peer_url: String,

    #[arg(long, default_value = "gateway-service-key")]
    bearer: String,

    #[arg(long, default_value = "task.execute")]
    skill: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let args = Args::parse();
    let client = A2aClient::new(&args.peer_url, &args.bearer);

    let card = client.get_agent_card().await?;
    println!("Peer Agent Card: {} @ {}", card.name, card.url);

    let task = client
        .message_send(
            &args.skill,
            Message {
                role: "user".into(),
                parts: vec![Part::Data {
                    data: json!({ "text": "hello from coop-demo" }),
                }],
            },
        )
        .await?;

    println!("Task {} status={:?}", task.id, task.status);
    if let Some(artifact) = task.artifact {
        println!("{}", serde_json::to_string_pretty(&artifact.data)?);
    }
    Ok(())
}
