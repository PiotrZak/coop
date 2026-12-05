//! Adapter (+ thin Facade) — Coop HTTP (`/fleets`, `/a2a`) behind [`CoopGateway`].

use serde_json::{json, Value};

use crate::domain::{Fleet, RunSequenceArgs, SequenceStageResult};
use crate::ports::CoopGateway;

#[derive(Clone)]
pub struct CoopHttpAdapter {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    dry_run: bool,
}

impl CoopHttpAdapter {
    pub fn from_env() -> Self {
        let dry_run = matches!(
            std::env::var("COOP_DRY_RUN")
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "1" | "true" | "yes"
        );
        Self {
            http: reqwest::Client::new(),
            base_url: std::env::var("COOP_BASE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:7090".into())
                .trim_end_matches('/')
                .into(),
            api_key: std::env::var("COOP_API_KEY")
                .unwrap_or_else(|_| "gateway-service-key".into()),
            dry_run,
        }
    }

    async fn a2a_send(
        &self,
        skill: &str,
        target_agent: &str,
        data: Value,
    ) -> anyhow::Result<Value> {
        let body: Value = self
            .http
            .post(format!("{}/a2a", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&json!({
                "jsonrpc": "2.0",
                "id": uuid::Uuid::new_v4().to_string(),
                "method": "message/send",
                "params": {
                    "skill": skill,
                    "target_agent": target_agent,
                    "message": {
                        "role": "user",
                        "parts": [{ "kind": "data", "data": data }]
                    }
                }
            }))
            .send()
            .await?
            .json()
            .await?;
        if body.get("error").is_some() {
            let msg = body
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("a2a error");
            anyhow::bail!("Coop {skill} failed: {msg}");
        }
        Ok(body.get("result").cloned().unwrap_or(Value::Null))
    }
}

impl CoopGateway for CoopHttpAdapter {
    fn base_url(&self) -> &str {
        &self.base_url
    }

    fn dry_run(&self) -> bool {
        self.dry_run
    }

    async fn load_fleet(&self, fleet_id: &str) -> anyhow::Result<Fleet> {
        let url = format!("{}/fleets/{}", self.base_url, fleet_id);
        let res = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .send()
            .await?;
        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            anyhow::bail!("GET /fleets/{fleet_id} → {status}: {body}");
        }
        Fleet::from_json(fleet_id, &res.json().await?)
    }

    async fn run_sequence(&self, args: RunSequenceArgs) -> anyhow::Result<SequenceStageResult> {
        let dry_run = args.dry_run || self.dry_run;
        let mut data = args.data;
        if let (Some(comment), Some(obj)) = (&args.review_comment, data.as_object_mut()) {
            obj.insert("reviewComment".into(), json!(comment));
        }
        let task = self
            .a2a_send(
                "procurement.sequence",
                "procurement-orchestrator",
                json!({ "on": args.on, "dry_run": dry_run, "data": data }),
            )
            .await?;
        Ok(SequenceStageResult::from_task(&task, dry_run))
    }
}
