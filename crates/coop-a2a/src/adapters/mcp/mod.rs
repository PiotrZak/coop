//! MCP Streamable HTTP adapter — skill name → `tools/call`.

use crate::agent_backend::AgentBackend;
use crate::http_base::HttpBackendBase;
use crate::models::{
    completed_task, message_from_params, Artifact, JsonRpcRequest, JsonRpcResponse, Message, Task,
};
use crate::observability::{observe_child, SpanAttrs};
use anyhow::{anyhow, bail, Context, Result};
use coop_recipes::ToolSchema;
use coop_registry::{is_exa_read_skill, AgentBackendConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct McpClient {
    base: HttpBackendBase,
    tools: Arc<Mutex<Option<HashMap<String, ToolSchema>>>>,
    /// Which URL form last worked: `true` = `…/mcp`, `false` = `…/mcp/`.
    /// Hosts disagree (Lindle 307s `/mcp` to `http://…/mcp/`; hosted Exa 404s `/mcp/`),
    /// so we start with the legacy `/mcp/` and fall back on 404 — see [`Self::post_mcp`].
    plain_path: Arc<AtomicBool>,
}

/// Result of one POST attempt. `NoRoute` (HTTP 404) is the only case worth retrying on
/// the other URL form: the host never processed the call.
enum Posted {
    Done(Value),
    NoRoute(anyhow::Error),
}

impl McpClient {
    pub fn new(cfg: AgentBackendConfig) -> Self {
        Self {
            base: HttpBackendBase::new(cfg),
            tools: Arc::new(Mutex::new(None)),
            plain_path: Arc::new(AtomicBool::new(false)),
        }
    }

    /// `X-Tenant-ID` is for our own MCPs (Lindle, bridges). A backend that only exposes
    /// public web tools (Exa) is a third party — don't hand it tenant identifiers.
    fn tenant_header<'a>(&self, tenant: &'a str) -> Option<&'a str> {
        let skills = &self.base.cfg.skills;
        let third_party_web = !skills.is_empty() && skills.iter().all(|s| is_exa_read_skill(s));
        (!third_party_web).then_some(tenant)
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

    /// `{base}/mcp` or `{base}/mcp/`. A registered `base_url` may or may not already end in `/mcp`.
    fn mcp_url(base: &str, trailing_slash: bool) -> String {
        let base = base.trim().trim_end_matches('/');
        let url = if base.ends_with("/mcp") {
            base.to_string()
        } else {
            format!("{base}/mcp")
        };
        if trailing_slash {
            format!("{url}/")
        } else {
            url
        }
    }

    /// POST a JSON-RPC body. Tries the legacy `/mcp/` first (what every host before Exa
    /// needed; Lindle 307-downgrades `/mcp`), then `/mcp` on a 404 (hosted Exa), and
    /// remembers the form that worked so later calls cost one request.
    /// Only a 404 triggers the retry — any other failure is returned as-is.
    async fn post_mcp(&self, body: &Value, tenant: &str) -> Result<Value> {
        let tenant = self.tenant_header(tenant);
        let plain_first = self.plain_path.load(Ordering::Relaxed);
        let mut no_route = None;
        for plain in [plain_first, !plain_first] {
            let url = Self::mcp_url(&self.base.cfg.base_url, !plain);
            match self.post_once(&url, body, tenant).await? {
                Posted::Done(v) => {
                    self.plain_path.store(plain, Ordering::Relaxed);
                    return Ok(v);
                }
                Posted::NoRoute(e) => no_route = Some(e),
            }
        }
        Err(no_route.unwrap_or_else(|| anyhow!("MCP POST failed")))
    }

    async fn post_once(&self, url: &str, body: &Value, tenant: Option<&str>) -> Result<Posted> {
        let mut req = self
            .base
            .authed(self.base.http.post(url))
            .timeout(std::time::Duration::from_secs(30))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .json(body);
        if let Some(t) = tenant {
            req = req.header("X-Tenant-ID", t);
        }
        let resp = req.send().await.with_context(|| format!("POST {url}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(Posted::NoRoute(anyhow!(
                "MCP {url} → HTTP {status}: {text}"
            )));
        }
        if !status.is_success() {
            return Err(anyhow!("MCP {url} → HTTP {status}: {text}"));
        }
        if text.is_empty() {
            return Ok(Posted::Done(json!({ "ok": true })));
        }
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            return Ok(Posted::Done(v));
        }
        for line in text.lines() {
            if let Some(data) = line.trim().strip_prefix("data:") {
                if let Ok(v) = serde_json::from_str::<Value>(data.trim()) {
                    return Ok(Posted::Done(v));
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

#[cfg(test)]
mod tests {
    use super::McpClient;
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        routing::post,
        Json, Router,
    };
    use coop_registry::{mcp_config_with_auth, AuthStyle};
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};

    #[test]
    fn mcp_url_builds_both_forms_from_any_registered_base() {
        for base in [
            "https://h.example",
            "https://h.example/",
            "https://h.example/mcp",
            "https://h.example/mcp/",
        ] {
            assert_eq!(
                McpClient::mcp_url(base, false),
                "https://h.example/mcp",
                "{base}"
            );
            assert_eq!(
                McpClient::mcp_url(base, true),
                "https://h.example/mcp/",
                "{base}"
            );
        }
        assert_eq!(
            McpClient::mcp_url("https://gateway.pipeworx.io/open-contracting", true),
            "https://gateway.pipeworx.io/open-contracting/mcp/"
        );
    }

    /// What the mock host saw: request paths, and the `X-Tenant-ID` of each request.
    #[derive(Default)]
    struct Seen {
        paths: Vec<String>,
        tenants: Vec<Option<String>>,
    }

    /// Mock MCP host serving only the listed paths (everything else 404s), optionally
    /// failing the served ones with `fail_status`.
    async fn host(
        serve: &'static [&'static str],
        fail_status: Option<u16>,
    ) -> (String, Arc<Mutex<Seen>>) {
        async fn handle(
            State((seen, fail)): State<(Arc<Mutex<Seen>>, Option<u16>)>,
            uri: axum::http::Uri,
            headers: HeaderMap,
            Json(body): Json<Value>,
        ) -> (StatusCode, Json<Value>) {
            let mut s = seen.lock().unwrap();
            s.paths.push(uri.path().to_string());
            s.tenants.push(
                headers
                    .get("x-tenant-id")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string),
            );
            if let Some(code) = fail {
                return (
                    StatusCode::from_u16(code).unwrap(),
                    Json(json!({"error":"boom"})),
                );
            }
            let id = body.get("id").cloned().unwrap_or(json!(1));
            (
                StatusCode::OK,
                Json(json!({"jsonrpc":"2.0","id":id,"result":{"ok":true}})),
            )
        }
        async fn missing(
            State((seen, _)): State<(Arc<Mutex<Seen>>, Option<u16>)>,
            uri: axum::http::Uri,
        ) -> StatusCode {
            seen.lock().unwrap().paths.push(uri.path().to_string());
            StatusCode::NOT_FOUND
        }
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut app = Router::new();
        for path in serve {
            app = app.route(path, post(handle));
        }
        let app = app
            .fallback(missing)
            .with_state((seen.clone(), fail_status));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), seen)
    }

    fn client(base: String, skills: &[&str]) -> McpClient {
        McpClient::new(mcp_config_with_auth(
            "t",
            base,
            "",
            skills.iter().map(|s| s.to_string()).collect(),
            AuthStyle::Bearer,
        ))
    }

    fn call() -> serde_json::Value {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x","arguments":{}}})
    }

    #[tokio::test]
    async fn slash_only_host_like_lindle_works_first_try() {
        let (base, seen) = host(&["/mcp/"], None).await;
        let c = client(format!("{base}/mcp"), &["list-all-suppliers"]);
        c.post_mcp(&call(), "acme").await.unwrap();
        c.post_mcp(&call(), "acme").await.unwrap();
        assert_eq!(seen.lock().unwrap().paths, ["/mcp/", "/mcp/"]);
    }

    #[tokio::test]
    async fn plain_only_host_like_exa_falls_back_once_then_remembers() {
        let (base, seen) = host(&["/mcp"], None).await;
        let c = client(format!("{base}/mcp"), &["web_search_exa"]);
        c.post_mcp(&call(), "acme").await.unwrap();
        c.post_mcp(&call(), "acme").await.unwrap();
        c.post_mcp(&call(), "acme").await.unwrap();
        assert_eq!(
            seen.lock().unwrap().paths,
            ["/mcp/", "/mcp", "/mcp", "/mcp"]
        );
    }

    #[tokio::test]
    async fn only_404_triggers_the_fallback() {
        let (base, seen) = host(&["/mcp/", "/mcp"], Some(500)).await;
        let c = client(base, &["list-all-suppliers"]);
        let err = c.post_mcp(&call(), "acme").await.unwrap_err().to_string();
        assert!(err.contains("500"), "{err}");
        assert_eq!(seen.lock().unwrap().paths, ["/mcp/"]);
    }

    #[tokio::test]
    async fn both_forms_404_reports_the_error() {
        let (base, seen) = host(&[], None).await;
        let c = client(base, &["list-all-suppliers"]);
        let err = c.post_mcp(&call(), "acme").await.unwrap_err().to_string();
        assert!(err.contains("404"), "{err}");
        assert_eq!(seen.lock().unwrap().paths.len(), 2);
    }

    #[tokio::test]
    async fn tenant_header_goes_to_our_mcps_but_not_to_exa() {
        let (base, seen) = host(&["/mcp/"], None).await;
        client(base.clone(), &["list-all-suppliers"])
            .post_mcp(&call(), "acme")
            .await
            .unwrap();
        client(base.clone(), &["web_search_exa", "web_fetch_exa"])
            .post_mcp(&call(), "acme")
            .await
            .unwrap();
        client(base, &["web_search_exa", "other_tool"])
            .post_mcp(&call(), "acme")
            .await
            .unwrap();
        assert_eq!(
            seen.lock().unwrap().tenants,
            [Some("acme".to_string()), None, Some("acme".to_string())]
        );
    }
}
