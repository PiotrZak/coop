//! MCP Streamable HTTP adapter — skill name → `tools/call`.

use crate::agent_backend::AgentBackend;
use crate::http_base::HttpBackendBase;
use crate::models::{
    completed_task, message_from_params, Artifact, JsonRpcRequest, JsonRpcResponse, Message, Task,
};
use crate::observability::{observe_child, SpanAttrs};
use anyhow::{anyhow, bail, Context, Result};
use coop_recipes::ToolSchema;
use coop_registry::AgentBackendConfig;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct McpClient {
    base: HttpBackendBase,
    tools: Arc<Mutex<Option<HashMap<String, ToolSchema>>>>,
}

impl McpClient {
    pub fn new(cfg: AgentBackendConfig) -> Self {
        Self {
            base: HttpBackendBase::new(cfg),
            tools: Arc::new(Mutex::new(None)),
        }
    }

    fn tenant_id(message: &Message, fallback: &str) -> String {
        message
            .data_value()
            .and_then(|v| {
                v.get("tenant_id")
                    .or_else(|| v.get("tenant"))
                    .and_then(|t| t.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| fallback.to_string())
    }

    fn tool_args(message: &Message) -> Value {
        let mut args = message.data_value().unwrap_or_else(|| json!({}));
        if let Some(obj) = args.as_object_mut() {
            obj.remove("tenant_id");
            obj.remove("tenantId");
            obj.remove("tenant");
            obj.remove("prior_hops");
        }
        args
    }

    async fn forward(&self, skill: &str, message: &Message) -> Result<Task> {
        let tenant = Self::tenant_id(message, &self.base.cfg.default_tenant_id);
        let data = self
            .tools_call(skill, Self::tool_args(message), &tenant)
            .await?;
        Ok(completed_task(
            skill,
            Artifact {
                name: format!("mcp_{skill}"),
                mime_type: "application/json".into(),
                data,
            },
            Message {
                role: "agent".into(),
                parts: vec![],
            },
        ))
    }

    async fn tools_call(&self, name: &str, arguments: Value, tenant: &str) -> Result<Value> {
        let attrs = SpanAttrs {
            metadata: json!({
                "backend.kind": "mcp",
                "agent_id": self.base.cfg.id,
                "skill": name,
                "tenant_id": tenant,
                "tool": name,
            }),
            input: Some(json!({
                "tool": name,
                "arguments": arguments,
                "tenant_id": tenant,
            })),
            tags: vec!["mcp".into(), "tools/call".into()],
            ..Default::default()
        };
        observe_child("mcp.tools_call", attrs, |sink| async move {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            });
            match self.post_mcp(&body, tenant).await {
                Ok(resp) => {
                    if let Some(err) = resp.get("error") {
                        sink.set_error(err.to_string());
                        return Err(anyhow!("MCP tools/call error: {err}"));
                    }
                    let result = resp.get("result").cloned().unwrap_or(resp);
                    sink.set_output(json!({
                        "tool": name,
                        "tenant_id": tenant,
                        "result": result.clone(),
                    }));
                    Ok(result)
                }
                Err(e) => {
                    sink.set_error(e.to_string());
                    Err(e)
                }
            }
        })
        .await
    }

    async fn tools_list(&self, tenant: &str) -> Result<HashMap<String, ToolSchema>> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {}
        });
        let resp = self.post_mcp(&body, tenant).await?;
        if let Some(err) = resp.get("error") {
            return Err(anyhow!("MCP tools/list error: {err}"));
        }
        let tools = resp
            .pointer("/result/tools")
            .or_else(|| resp.get("tools"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = HashMap::new();
        for tool in tools {
            if let (Some(name), Some(schema)) = (
                tool.get("name").and_then(|v| v.as_str()),
                ToolSchema::from_mcp_tool(&tool),
            ) {
                out.insert(name.to_string(), schema);
            }
        }
        Ok(out)
    }

    async fn cached_schema(&self, skill: &str) -> Option<ToolSchema> {
        {
            let guard = self.tools.lock().await;
            if let Some(map) = guard.as_ref() {
                return map.get(skill).cloned();
            }
        }
        let listed = self
            .tools_list(&self.base.cfg.default_tenant_id)
            .await
            .ok()?;
        let schema = listed.get(skill).cloned();
        *self.tools.lock().await = Some(listed);
        schema
    }

    fn mcp_url(base: &str) -> String {
        // Some hosts 307 `/mcp` → `http://…/mcp/`; keep HTTPS + trailing slash.
        let base = base.trim_end_matches('/');
        if base.ends_with("/mcp") {
            format!("{base}/")
        } else {
            format!("{base}/mcp/")
        }
    }

    async fn post_mcp(&self, body: &Value, tenant: &str) -> Result<Value> {
        let url = Self::mcp_url(&self.base.cfg.base_url);

        let resp = self
            .base
            .authed(self.base.http.post(&url))
            .timeout(std::time::Duration::from_secs(30))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("X-Tenant-ID", tenant)
            .json(body)
            .send()
            .await
            .with_context(|| format!("POST {url}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!("MCP {url} → HTTP {status}: {text}"));
        }
        if text.is_empty() {
            return Ok(json!({ "ok": true }));
        }
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            return Ok(v);
        }
        for line in text.lines() {
            if let Some(data) = line.trim().strip_prefix("data:") {
                if let Ok(v) = serde_json::from_str::<Value>(data.trim()) {
                    return Ok(v);
                }
            }
        }
        Err(anyhow!("MCP decode failed: {text}"))
    }
}

impl AgentBackend for McpClient {
    fn config(&self) -> &AgentBackendConfig {
        self.base.config()
    }

    fn ensure_ready(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move {
            let body = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": { "name": "coop-gateway", "version": env!("CARGO_PKG_VERSION") }
                }
            });
            let resp = self
                .post_mcp(&body, &self.base.cfg.default_tenant_id)
                .await
                .context("MCP initialize")?;
            if resp.get("error").is_some() {
                bail!("MCP initialize error: {resp}");
            }
            tracing::info!(
                id = %self.base.cfg.id,
                url = %self.base.cfg.base_url,
                "Mcp backend connected"
            );
            Ok(())
        })
    }

    fn dispatch_skill<'a>(
        &'a self,
        skill: &'a str,
        req: &'a JsonRpcRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<JsonRpcResponse>> + Send + 'a>>
    {
        Box::pin(async move {
            let task = self
                .forward(skill, &message_from_params(&req.params))
                .await?;
            Ok(JsonRpcResponse::ok(req.id.clone(), json!(task)))
        })
    }

    fn tool_schema<'a>(
        &'a self,
        skill: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<ToolSchema>> + Send + 'a>> {
        Box::pin(async move { self.cached_schema(skill).await })
    }

    fn list_mcp_tools(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<Vec<String>>>> + Send + '_>>
    {
        Box::pin(async move {
            let listed = self.tools_list(&self.base.cfg.default_tenant_id).await?;
            let mut names: Vec<String> = listed.keys().cloned().collect();
            names.sort();
            *self.tools.lock().await = Some(listed);
            Ok(Some(names))
        })
    }
}
