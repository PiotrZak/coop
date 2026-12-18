//! AgentsHttp adapter — skill→Lindle `/agents/...` route map (path templates ok).

use crate::agent_backend::AgentBackend;
use crate::http_base::HttpBackendBase;
use crate::models::{
    completed_task, message_from_params, Artifact, JsonRpcRequest, JsonRpcResponse, Message, Task,
};
use crate::observability::{observe_child, SpanAttrs};
use anyhow::{bail, Result};
use coop_registry::AgentBackendConfig;
use serde_json::{json, Value};

#[derive(Clone)]
pub struct AgentsHttpClient {
    base: HttpBackendBase,
}

impl AgentsHttpClient {
    pub fn new(cfg: AgentBackendConfig) -> Self {
        Self {
            base: HttpBackendBase::new(cfg),
        }
    }

    /// Fill `{param}` segments from payload (and `default_tenant_id` for `tenantId`).
    pub fn fill_path(path: &str, payload: &Value, default_tenant_id: &str) -> Result<String> {
        let mut out = path.to_string();
        while let Some(start) = out.find('{') {
            let Some(end) = out[start..].find('}') else {
                bail!("unclosed path template in `{path}`");
            };
            let end = start + end;
            let key = &out[start + 1..end];
            let raw = payload.get(key).or_else(|| match key {
                "tenantId" => payload.get("tenant_id"),
                "insightId" => payload.get("insight_id"),
                "correlationId" => payload.get("correlation_id"),
                "contractId" => payload.get("contract_id"),
                _ => None,
            });
            let val = match raw {
                Some(Value::String(s)) if !s.is_empty() => s.clone(),
                Some(Value::Null) | None if key == "tenantId" && !default_tenant_id.is_empty() => {
                    default_tenant_id.to_string()
                }
                Some(v) if !v.is_null() => v.to_string().trim_matches('"').to_string(),
                _ if key == "tenantId" && !default_tenant_id.is_empty() => {
                    default_tenant_id.to_string()
                }
                _ => bail!("missing path param `{key}` for `{path}`"),
            };
            out.replace_range(start..=end, &val);
        }
        Ok(out)
    }

    fn ensure_tenant(payload: Value, default_tenant_id: &str) -> Value {
        let Value::Object(mut map) = payload else {
            return json!({
                "tenantId": default_tenant_id,
                "message": payload,
            });
        };
        if !map.contains_key("tenantId") && !map.contains_key("tenant_id") {
            map.insert(
                "tenantId".into(),
                Value::String(default_tenant_id.to_string()),
            );
        }
        Value::Object(map)
    }

    async fn forward(&self, skill: &str, message: &Message) -> Result<Task> {
        let route = self.base.cfg.route_for(skill).ok_or_else(|| {
            anyhow::anyhow!(
                "agent `{}` has no route for skill `{skill}`",
                self.base.cfg.id
            )
        })?;
        let raw = message.data_value().unwrap_or_else(|| json!({}));
        let payload = Self::ensure_tenant(raw, &self.base.cfg.default_tenant_id);
        let path = Self::fill_path(&route.path, &payload, &self.base.cfg.default_tenant_id)?;
        let (query, body) = HttpBackendBase::split_payload(route, &payload, false);
        let data = self
            .base
            .request_json(&route.method, &path, query.as_ref(), body.as_ref())
            .await?;
        Ok(completed_task(
            skill,
            Artifact {
                name: format!("agents_http_{skill}"),
                mime_type: "application/json".into(),
                data,
            },
            Message {
                role: "agent".into(),
                parts: vec![],
            },
        ))
    }
}

impl AgentBackend for AgentsHttpClient {
    fn config(&self) -> &AgentBackendConfig {
        self.base.config()
    }

    fn ensure_ready(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move { self.base.ensure_ready("AgentsHttp backend connected").await })
    }

    fn dispatch_skill<'a>(
        &'a self,
        skill: &'a str,
        req: &'a JsonRpcRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<JsonRpcResponse>> + Send + 'a>>
    {
        Box::pin(async move {
            if !self.base.cfg.supports(skill) {
                bail!(
                    "agent `{}` does not support skill `{skill}`",
                    self.base.cfg.id
                );
            }
            let message = message_from_params(&req.params);
            let attrs = SpanAttrs {
                metadata: json!({
                    "backend.kind": "agents_http",
                    "agent_id": self.base.cfg.id,
                    "skill": skill,
                }),
                input: Some(json!({
                    "skill": skill,
                    "data": message.data_value().unwrap_or(json!({})),
                })),
                tags: vec!["agents_http".into()],
                ..Default::default()
            };
            observe_child("agents_http.dispatch", attrs, |sink| async move {
                match self.forward(skill, &message).await {
                    Ok(task) => {
                        sink.set_output(json!({
                            "skill": skill,
                            "agent_id": self.base.cfg.id,
                            "task": task,
                        }));
                        Ok(JsonRpcResponse::ok(req.id.clone(), json!(task)))
                    }
                    Err(e) => {
                        sink.set_error(e.to_string());
                        Err(e)
                    }
                }
            })
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_tenant_and_contract() {
        let path = AgentsHttpClient::fill_path(
            "/agents/contract/{tenantId}/{contractId}",
            &json!({"tenantId":"t1","contractId":"c9"}),
            "demo",
        )
        .unwrap();
        assert_eq!(path, "/agents/contract/t1/c9");
    }

    #[test]
    fn tenant_defaults() {
        let path = AgentsHttpClient::fill_path(
            "/agents/tenant-profile/{tenantId}",
            &json!({}),
            "demo-tenant",
        )
        .unwrap();
        assert_eq!(path, "/agents/tenant-profile/demo-tenant");
    }

    #[test]
    fn ensure_tenant_injects() {
        let v = AgentsHttpClient::ensure_tenant(json!({"title":"x"}), "demo");
        assert_eq!(v["tenantId"], "demo");
        assert_eq!(v["title"], "x");
    }
}
