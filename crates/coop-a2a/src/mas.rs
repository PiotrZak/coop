//! Generic HTTP skill→route adapter ([`AgentBackendKind::MasHttp`](coop_application::AgentBackendKind::MasHttp)).

use crate::agent_backend::AgentBackend;
use crate::http_base::HttpBackendBase;
use crate::models::{
    completed_task, message_from_params, Artifact, JsonRpcRequest, JsonRpcResponse, Message, Part,
};
use anyhow::{bail, Result};
use coop_application::AgentBackendConfig;
use serde_json::{json, Value};

#[derive(Clone)]
pub struct MasHttpClient {
    base: HttpBackendBase,
}

impl MasHttpClient {
    pub fn new(cfg: AgentBackendConfig) -> Self {
        Self {
            base: HttpBackendBase::new(cfg),
        }
    }

    async fn forward(&self, skill: &str, message: &Message) -> Result<Value> {
        let route = self.base.cfg.route_for(skill).ok_or_else(|| {
            anyhow::anyhow!(
                "agent `{}` has no route for skill `{skill}`",
                self.base.cfg.id
            )
        })?;
        let payload = message.data_value().unwrap_or_else(|| json!({}));
        let (query, body) = HttpBackendBase::split_payload(route, &payload, true);
        self.base
            .request_json(&route.method, &route.path, query.as_ref(), body.as_ref())
            .await
    }
}

impl AgentBackend for MasHttpClient {
    fn config(&self) -> &AgentBackendConfig {
        self.base.config()
    }

    fn ensure_ready(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move { self.base.ensure_ready("HTTP route adapter connected").await })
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
            let data = self
                .forward(skill, &message_from_params(&req.params))
                .await?;
            let task = completed_task(
                skill,
                Artifact {
                    name: format!("{}_{skill}", self.base.cfg.id),
                    mime_type: "application/json".into(),
                    data,
                },
                Message {
                    role: "agent".into(),
                    parts: vec![Part::Text {
                        text: format!("`{}` `{skill}` completed", self.base.cfg.id),
                    }],
                },
            );
            Ok(JsonRpcResponse::ok(req.id.clone(), json!(task)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coop_application::SkillRoute;

    #[test]
    fn query_only_posts_empty_body() {
        let route = SkillRoute::new("vote", "POST", "/decision/vote", true);
        let (_, b) = HttpBackendBase::split_payload(&route, &json!({"decision":"x"}), true);
        assert_eq!(b.unwrap(), json!({}));
    }
}
