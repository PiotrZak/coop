//! Coop HTTP client (fleet + A2A). Activities depend on this, not raw reqwest.

use serde_json::{json, Value};

#[derive(Clone)]
pub struct CoopClient {
    http: reqwest::Client,
    pub base_url: String,
    api_key: String,
    pub dry_run: bool,
}

impl CoopClient {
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

    pub async fn get_fleet_json(&self, fleet_id: &str) -> anyhow::Result<Value> {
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
        Ok(res.json().await?)
    }

    pub async fn a2a_send(
        &self,
        skill: &str,
        target_agent: &str,
        data: Value,
    ) -> anyhow::Result<Value> {
        let url = format!("{}/a2a", self.base_url);
        let body: Value = self
            .http
            .post(&url)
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
