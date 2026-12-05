//! Coop HTTP transport — auth + request/response only (no domain parsing).

use serde_json::{json, Value};

use crate::config::CoopConfig;

#[derive(Clone)]
pub struct CoopClient {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl CoopClient {
    pub fn new(config: &CoopConfig) -> Self {
        Self {
            http: reqwest::Client::new(),
            base_url: config.base_url.clone(),
            api_key: config.api_key.clone(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn get_fleet_json(&self, fleet_id: &str) -> anyhow::Result<Value> {
        let url = format!("{}/fleets/{}", self.base_url, fleet_id);
        let res = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("GET {url}: {e}"))?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(anyhow::anyhow!("GET /fleets/{fleet_id} → {status}: {body}"));
        }

        res.json()
            .await
            .map_err(|e| anyhow::anyhow!("fleet json: {e}"))
    }

    pub async fn a2a_send(
        &self,
        skill: &str,
        target_agent: &str,
        data: Value,
    ) -> anyhow::Result<Value> {
        let rpc = json!({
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
        });

        let url = format!("{}/a2a", self.base_url);
        let res = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&rpc)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("POST {url}: {e}"))?;

        let status = res.status();
        let body: Value = res
            .json()
            .await
            .map_err(|e| anyhow::anyhow!("a2a json: {e}"))?;

        if !status.is_success() || body.get("error").is_some() {
            let msg = body
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown a2a error");
            return Err(anyhow::anyhow!("Coop {skill} failed: {msg}"));
        }

        Ok(body.get("result").cloned().unwrap_or(Value::Null))
    }
}
