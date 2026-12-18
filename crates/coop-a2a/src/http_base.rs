//! Shared HTTP + auth for adapters.

use anyhow::{bail, Context, Result};
use coop_registry::{AgentBackendConfig, AuthStyle, SkillRoute};
use reqwest::{Client, RequestBuilder};
use serde_json::{json, Value};

#[derive(Clone)]
pub struct HttpBackendBase {
    pub http: Client,
    pub cfg: AgentBackendConfig,
}

impl HttpBackendBase {
    pub fn new(cfg: AgentBackendConfig) -> Self {
        Self {
            http: Client::new(),
            cfg,
        }
    }

    pub fn config(&self) -> &AgentBackendConfig {
        &self.cfg
    }

    pub fn authed(&self, req: RequestBuilder) -> RequestBuilder {
        // Anonymous MCP (empty secret) — no auth headers (e.g. Pipeworx rate-limited public).
        if self.cfg.auth_secret.is_empty() {
            return req;
        }
        let req = req.header("Authorization", format!("Bearer {}", self.cfg.auth_secret));
        match self.cfg.auth_style {
            AuthStyle::Bearer => req,
            AuthStyle::BearerAndLindleHeader => {
                req.header("X-Lindle-Agents-Secret", &self.cfg.auth_secret)
            }
            AuthStyle::McpSecret => req.header("X-MCP-Secret", &self.cfg.auth_secret),
        }
    }

    pub async fn ensure_ready(&self, label: &str) -> Result<()> {
        let url = format!("{}{}", self.cfg.base_url, self.cfg.health_path);
        let resp = self
            .authed(self.http.get(&url))
            .send()
            .await
            .context("health request")?;
        if !resp.status().is_success() {
            bail!(
                "agent `{}` not ready at {} (HTTP {})",
                self.cfg.id,
                self.cfg.base_url,
                resp.status()
            );
        }
        tracing::info!(id = %self.cfg.id, kind = ?self.cfg.kind, url = %self.cfg.base_url, "{label}");
        Ok(())
    }

    pub async fn post_json(&self, path: &str, body: &Value) -> Result<Value> {
        self.request_json("POST", path, None, Some(body)).await
    }

    /// Split payload into query/body. `post_as_query`: MAS-style POST also sends query.
    /// Optional `$query` / `$body` overrides. GET and `query_only` → query (+ empty body).
    pub fn split_payload(
        route: &SkillRoute,
        payload: &Value,
        post_as_query: bool,
    ) -> (Option<Value>, Option<Value>) {
        if let Some(obj) = payload.as_object() {
            if obj.contains_key("$query") || obj.contains_key("$body") {
                return (obj.get("$query").cloned(), obj.get("$body").cloned());
            }
        }
        match route.method.to_uppercase().as_str() {
            "GET" => (Some(payload.clone()), None),
            _ if route.query_only => (Some(payload.clone()), Some(json!({}))),
            _ if post_as_query => (Some(payload.clone()), Some(payload.clone())),
            _ => (None, Some(payload.clone())),
        }
    }

    /// Flatten JSON object → query pairs; arrays become repeated keys (FastAPI `List` query).
    pub fn query_pairs(query: &Value) -> Vec<(String, String)> {
        let Value::Object(map) = query else {
            return Vec::new();
        };
        let mut pairs = Vec::new();
        for (k, v) in map {
            match v {
                Value::Null => {}
                Value::Array(items) => {
                    for item in items {
                        match item {
                            Value::Null => {}
                            Value::String(s) => pairs.push((k.clone(), s.clone())),
                            other => pairs.push((k.clone(), other.to_string())),
                        }
                    }
                }
                Value::String(s) => pairs.push((k.clone(), s.clone())),
                other => pairs.push((k.clone(), other.to_string())),
            }
        }
        pairs
    }

    /// GET/POST; non-JSON bodies become `{"raw": "..."}`.
    pub async fn request_json(
        &self,
        method: &str,
        path: &str,
        query: Option<&Value>,
        body: Option<&Value>,
    ) -> Result<Value> {
        let url = format!("{}{path}", self.cfg.base_url);
        let mut req = match method.to_uppercase().as_str() {
            "GET" => self.http.get(&url),
            "POST" => self.http.post(&url),
            other => bail!("unsupported HTTP method `{other}`"),
        };
        if let Some(q) = query {
            let pairs = Self::query_pairs(q);
            if !pairs.is_empty() {
                req = req.query(&pairs);
            }
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = self
            .authed(req)
            .send()
            .await
            .with_context(|| format!("{method} {path}"))?;
        let status = resp.status();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            bail!("backend {path} → HTTP {status}: {text}");
        }
        if text.is_empty() {
            return Ok(json!({ "ok": true }));
        }
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            return Ok(v);
        }
        Ok(json!({
            "raw": text,
            "content_type": content_type,
        }))
    }
}
