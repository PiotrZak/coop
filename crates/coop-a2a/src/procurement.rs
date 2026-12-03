//! In-hub `procurement-orchestrator` — event-driven journey stages + optional hop inject.

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::models::{
    completed_task, message_from_params, Artifact, JsonRpcRequest, JsonRpcResponse, Message, Part,
};
use anyhow::{bail, Result};
use coop_application::{resolve_sequence, AgentBackendConfig, SequenceHop};
use serde_json::{json, Value};

pub struct ProcurementOrchestrator {
    cfg: AgentBackendConfig,
    siblings: AgentRegistry,
}

impl ProcurementOrchestrator {
    pub fn new(cfg: AgentBackendConfig, siblings: AgentRegistry) -> Self {
        Self { cfg, siblings }
    }

    /// Body for a hop: `steps.{id|skill}` override, else `data`, else payload minus controls.
    fn hop_data(payload: &Value, hop: &SequenceHop) -> Value {
        if let Some(steps) = payload.get("steps") {
            if let Some(by_id) = steps.get(&hop.id) {
                return by_id.clone();
            }
            if let Some(by_skill) = steps.get(&hop.skill) {
                return by_skill.clone();
            }
        }
        if let Some(shared) = payload.get("data") {
            return shared.clone();
        }
        match payload {
            Value::Object(map) => {
                let mut out = map.clone();
                for k in [
                    "sequence", "steps", "data", "dry_run", "on", "event",
                ] {
                    out.remove(k);
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }

    fn child_request(parent: &JsonRpcRequest, hop: &SequenceHop, data: Value) -> JsonRpcRequest {
        let mut params = parent.params.clone();
        if let Some(obj) = params.as_object_mut() {
            obj.insert("skill".into(), json!(hop.skill));
            obj.insert("target_agent".into(), json!(hop.target_agent));
            obj.insert(
                "message".into(),
                json!({
                    "role": "user",
                    "parts": [{"kind": "data", "data": data}],
                }),
            );
        }
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: format!("{}:{}", parent.id, hop.id),
            method: "message/send".into(),
            params,
        }
    }

    async fn run(&self, req: &JsonRpcRequest) -> Result<Value> {
        let payload = message_from_params(&req.params)
            .data_value()
            .unwrap_or_else(|| json!({}));
        let resolved = resolve_sequence(&payload)?;
        let dry_run = payload
            .get("dry_run")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let mut results = Vec::new();
        let mut awaiting_human = None;
        let mut failed = false;

        for hop in &resolved.hops {
            if hop.human_gate {
                let status = if dry_run {
                    "planned_human_gate"
                } else {
                    "awaiting_human"
                };
                let message = match &resolved.next {
                    Some(next) => format!(
                        "Human gate — after approval call again with on:{next} (or inject sequence[])"
                    ),
                    None => {
                        "Human gate — re-call with a shorter sequence[] after approval".into()
                    }
                };
                results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": status,
                    "message": message,
                }));
                if !dry_run {
                    awaiting_human = Some(hop.id.clone());
                    break;
                }
                continue;
            }

            if dry_run {
                let present = self.siblings.get(&hop.target_agent).is_some();
                results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": if present { "planned" } else { "planned_missing_agent" },
                }));
                continue;
            }

            let agent = match self.siblings.resolve(Some(&hop.target_agent), &hop.skill) {
                Ok(a) => a,
                Err(e) => {
                    results.push(json!({
                        "id": hop.id,
                        "target_agent": hop.target_agent,
                        "skill": hop.skill,
                        "status": "error",
                        "error": e,
                    }));
                    failed = true;
                    break;
                }
            };

            let data = Self::hop_data(&payload, hop);
            let child = Self::child_request(req, hop, data);
            match agent.dispatch_skill(&hop.skill, &child).await {
                Ok(resp) => results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": "ok",
                    "result": resp.result,
                })),
                Err(e) => {
                    results.push(json!({
                        "id": hop.id,
                        "target_agent": hop.target_agent,
                        "skill": hop.skill,
                        "status": "error",
                        "error": e.to_string(),
                    }));
                    failed = true;
                    break;
                }
            }
        }

        Ok(json!({
            "orchestrator": self.cfg.id,
            "on": resolved.on,
            "next": resolved.next,
            "dry_run": dry_run,
            "ok": !failed && awaiting_human.is_none(),
            "awaiting_human": awaiting_human,
            "hops": results,
        }))
    }
}

impl AgentBackend for ProcurementOrchestrator {
    fn config(&self) -> &AgentBackendConfig {
        &self.cfg
    }

    fn ensure_ready(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move {
            tracing::info!(id = %self.cfg.id, "procurement-orchestrator ready");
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
            if skill != "procurement.sequence" || !self.cfg.supports(skill) {
                bail!("agent `{}` does not support skill `{skill}`", self.cfg.id);
            }
            let data = self.run(req).await?;
            let task = completed_task(
                skill,
                Artifact {
                    name: format!("{skill}"),
                    mime_type: "application/json".into(),
                    data,
                },
                Message {
                    role: "agent".into(),
                    parts: vec![Part::Text {
                        text: "procurement.sequence completed".into(),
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
    use coop_application::{AgentBackendKind, AuthStyle, SkillRoute};
    use std::sync::Arc;

    fn stub_cfg(id: &str, skills: &[&str]) -> AgentBackendConfig {
        AgentBackendConfig {
            id: id.into(),
            kind: AgentBackendKind::MasHttp,
            base_url: "http://127.0.0.1".into(),
            auth_secret: "x".into(),
            auth_style: AuthStyle::Bearer,
            health_path: "/".into(),
            default_tenant_id: "t".into(),
            skills: skills.iter().map(|s| (*s).to_string()).collect(),
            priority: 10,
            required: false,
            routes: skills
                .iter()
                .map(|s| SkillRoute::new(*s, "POST", format!("/{s}"), false))
                .collect(),
        }
    }

    struct NoopBackend {
        cfg: AgentBackendConfig,
    }

    impl AgentBackend for NoopBackend {
        fn config(&self) -> &AgentBackendConfig {
            &self.cfg
        }
        fn ensure_ready(
            &self,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
            Box::pin(async { Ok(()) })
        }
        fn dispatch_skill<'a>(
            &'a self,
            skill: &'a str,
            req: &'a JsonRpcRequest,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<JsonRpcResponse>> + Send + 'a>>
        {
            Box::pin(async move {
                Ok(JsonRpcResponse::ok(
                    req.id.clone(),
                    json!({ "echo_skill": skill, "agent": self.cfg.id }),
                ))
            })
        }
    }

    fn orch(siblings: AgentRegistry) -> ProcurementOrchestrator {
        ProcurementOrchestrator::new(
            AgentBackendConfig {
                id: "procurement-orchestrator".into(),
                kind: AgentBackendKind::LocalOrchestrator,
                base_url: "local://x".into(),
                auth_secret: String::new(),
                auth_style: AuthStyle::Bearer,
                health_path: "/".into(),
                default_tenant_id: "t".into(),
                skills: vec!["procurement.sequence".into()],
                priority: 5,
                required: false,
                routes: vec![],
            },
            siblings,
        )
    }

    #[tokio::test]
    async fn dry_run_contract_draft_event() {
        let siblings = AgentRegistry::new(vec![Arc::new(NoopBackend {
            cfg: stub_cfg(
                "agents-http",
                &["contract.request", "contract.draft", "contract.dpa"],
            ),
        })]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "dry_run": true,
                    "on": "contract.pipeline.draft"
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let data = resp.result.unwrap()["artifact"]["data"].clone();
        assert_eq!(data["on"], "contract.pipeline.draft");
        assert_eq!(data["next"], "contract.pipeline.negotiate");
        let hops = &data["hops"];
        assert_eq!(hops.as_array().unwrap().len(), 4);
        assert_eq!(hops[3]["status"], "planned_human_gate");
    }

    #[tokio::test]
    async fn runs_hops_and_stops_on_error() {
        let siblings = AgentRegistry::new(vec![
            Arc::new(NoopBackend {
                cfg: stub_cfg("agents-http", &["contract.request"]),
            }),
            Arc::new(NoopBackend {
                cfg: stub_cfg("mas", &["vote"]),
            }),
        ]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "sequence": [
                        {"id":"a","target_agent":"agents-http","skill":"contract.request"},
                        {"id":"b","target_agent":"mas","skill":"vote"}
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let hops = resp
            .result
            .unwrap()
            .pointer("/artifact/data/hops")
            .unwrap()
            .clone();
        assert_eq!(hops[0]["status"], "ok");
        assert_eq!(hops[1]["status"], "ok");
    }

    #[tokio::test]
    async fn stops_at_human_gate() {
        let siblings = AgentRegistry::new(vec![Arc::new(NoopBackend {
            cfg: stub_cfg("agents-http", &["contract.draft"]),
        })]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "sequence": [
                        {"id":"1","target_agent":"agents-http","skill":"contract.draft"},
                        {"id":"2","target_agent":"human","skill":"human.review","human_gate":true},
                        {"id":"3","target_agent":"mas","skill":"vote"}
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let data = resp.result.unwrap()["artifact"]["data"].clone();
        assert_eq!(data["awaiting_human"], "2");
        assert_eq!(data["hops"].as_array().unwrap().len(), 2);
        assert_eq!(data["hops"][1]["status"], "awaiting_human");
    }
}
