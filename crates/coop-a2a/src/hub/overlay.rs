//! Overlay resolve, fill/override dispatch, and nested port AuthZ.

use super::{AuthContext, HubError, HubService};
use crate::agent_backend::AgentBackend;
use crate::models::{
    completed_task, message_from_params, Artifact, JsonRpcRequest, JsonRpcResponse, Message,
};
use async_trait::async_trait;
use coop_graph::{run, PortHost, PortTarget, RunError};
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex};

fn overlay_graph<'a>(
    agent: &str,
    skill: &str,
    catalog: &'a coop_graph::CompiledCatalog,
) -> Option<&'a coop_graph::OverlayBinding> {
    if !runner_enabled() {
        return None;
    }
    let overlay = catalog.overlay(agent, skill)?;
    catalog.graph(&overlay.graph)?;
    Some(overlay)
}

pub(super) fn runner_enabled() -> bool {
    !matches!(
        crate::env_nonempty("COOP_GRAPH")
            .as_deref()
            .unwrap_or("1")
            .to_ascii_lowercase()
            .as_str(),
        "0" | "false" | "off" | "no"
    )
}

impl HubService {
    pub fn with_catalog(self, catalog: coop_graph::CompiledCatalog) -> Self {
        *self
            .graphs
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = catalog;
        self
    }

    fn read_catalog<R>(&self, f: impl FnOnce(&coop_graph::CompiledCatalog) -> R) -> R {
        let catalog = self
            .graphs
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&catalog)
    }

    pub async fn reload_graphs(&self) -> Result<(), HubError> {
        let Some(store) = &self.store else {
            return Ok(());
        };
        let catalog = store
            .load_compiled_catalog()
            .await
            .map_err(|e| HubError::Auth {
                status: axum::http::StatusCode::SERVICE_UNAVAILABLE,
                code: -32004,
                message: format!("503 Service Unavailable: overlay catalog ({e})"),
            })?;
        *self
            .graphs
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = catalog;
        Ok(())
    }

    pub fn catalog_overlays(&self) -> Vec<coop_graph::OverlayBinding> {
        self.read_catalog(|catalog| catalog.overlays().cloned().collect())
    }

    pub(super) fn resolve_effective(
        &self,
        target: Option<&str>,
        skill: &str,
    ) -> Result<Arc<dyn AgentBackend>, HubError> {
        self.read_catalog(|catalog| {
            if let Some(id) = target {
                let agent = self.agents.get(id).ok_or_else(|| HubError::BadRequest {
                    code: -32602,
                    message: format!("unknown target_agent `{id}`"),
                })?;
                if self.agent_supports_effective(&agent, skill, catalog) {
                    return Ok(agent);
                }
                return Err(HubError::BadRequest {
                    code: -32602,
                    message: format!("agent `{id}` does not support skill `{skill}`"),
                });
            }
            self.agents
                .list()
                .into_iter()
                .filter(|agent| self.agent_supports_effective(agent, skill, catalog))
                .min_by_key(|agent| agent.config().priority)
                .ok_or_else(|| HubError::BadRequest {
                    code: -32602,
                    message: format!("no registered agent for skill `{skill}`"),
                })
        })
    }

    fn agent_supports_effective(
        &self,
        agent: &Arc<dyn AgentBackend>,
        skill: &str,
        catalog: &coop_graph::CompiledCatalog,
    ) -> bool {
        agent.config().supports(skill) || overlay_graph(agent.id(), skill, catalog).is_some()
    }

    pub fn should_run_overlay(&self, agent: &dyn AgentBackend, skill: &str) -> bool {
        self.read_catalog(|catalog| {
            overlay_graph(agent.id(), skill, catalog).is_some_and(|overlay| {
                overlay.mode == coop_graph::OverlayMode::Override || !agent.config().supports(skill)
            })
        })
    }

    pub(super) async fn run_overlay(
        &self,
        auth: &AuthContext,
        agent: &dyn AgentBackend,
        skill: &str,
        req: &JsonRpcRequest,
        stack: &Mutex<Vec<(String, String)>>,
    ) -> Result<JsonRpcResponse, HubError> {
        let (overlay, graph) = self.read_catalog(|catalog| {
            let overlay = catalog.overlay(agent.id(), skill).cloned().ok_or_else(|| {
                HubError::BadRequest {
                    code: -32602,
                    message: format!("agent `{}` does not support skill `{skill}`", agent.id()),
                }
            })?;
            let graph =
                catalog
                    .graph(&overlay.graph)
                    .cloned()
                    .ok_or_else(|| HubError::BadRequest {
                        code: -32602,
                        message: format!(
                            "overlay `{}` + `{skill}` references missing graph `{}`",
                            agent.id(),
                            overlay.graph
                        ),
                    })?;
            Ok::<_, HubError>((overlay, graph))
        })?;

        let hop = (agent.id().to_string(), skill.to_string());
        {
            let mut frames = stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if frames.iter().any(|frame| frame == &hop) {
                return Err(HubError::BadRequest {
                    code: -32602,
                    message: format!(
                        "overlay `{}` + `{skill}` re-entered without overlay bypass",
                        agent.id()
                    ),
                });
            }
            frames.push(hop);
        }
        let _pop = PopFrame(stack);

        let host = HubPorts {
            hub: self,
            auth,
            overlay_agent: agent.id(),
            req,
            stack,
            nested_error: Mutex::new(None),
        };
        let state = match run(&graph, &overlay, hop_state(req), &host).await {
            Ok(state) => state,
            Err(e) => {
                if let Some(err) = host
                    .nested_error
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
                {
                    return Err(err);
                }
                if e.is_invalid() {
                    return Err(HubError::BadRequest {
                        code: -32602,
                        message: e.to_string(),
                    });
                }
                return Err(HubError::Upstream(anyhow::anyhow!(e)));
            }
        };
        Ok(JsonRpcResponse::ok(
            req.id.clone(),
            serde_json::to_value(completed_task(
                skill,
                Artifact {
                    name: format!("overlay_{skill}"),
                    mime_type: "application/json".into(),
                    data: Value::Object(state),
                },
                Message {
                    role: "agent".into(),
                    parts: vec![],
                },
            ))
            .expect("completed overlay task serializes"),
        ))
    }

    async fn invoke_port(
        &self,
        auth: &AuthContext,
        overlay_agent: &str,
        req: &JsonRpcRequest,
        target: &PortTarget,
        state: &Map<String, Value>,
        stack: &Mutex<Vec<(String, String)>>,
    ) -> Result<Value, HubError> {
        self.authorize_principal(auth, &target.skill)?;
        self.ensure_fleet_membership(&auth.principal, &target.agent, auth.trust)?;
        self.ensure_same_fleet(overlay_agent, &target.agent)?;

        let nested = port_request(req, target, state);
        super::membership::check_tenant_alignment(auth, &nested)?;
        let agent = self.resolve_effective(Some(&target.agent), &target.skill)?;
        let resp = if target.bypass_overlay {
            if !agent.config().supports(&target.skill) {
                return Err(HubError::BadRequest {
                    code: -32602,
                    message: format!(
                        "agent `{}` has no native skill `{}` for overlay bypass",
                        target.agent, target.skill
                    ),
                });
            }
            agent
                .dispatch_skill(&target.skill, &nested)
                .await
                .map_err(super::upstream_err)?
        } else if self.should_run_overlay(agent.as_ref(), &target.skill) {
            self.run_overlay(auth, agent.as_ref(), &target.skill, &nested, stack)
                .await?
        } else {
            agent
                .dispatch_skill(&target.skill, &nested)
                .await
                .map_err(super::upstream_err)?
        };
        if let Some(err) = resp.error {
            return Err(HubError::Upstream(anyhow::anyhow!(err.message)));
        }
        Ok(artifact_data(resp.result.unwrap_or(Value::Null)))
    }

    fn authorize_principal(&self, auth: &AuthContext, skill: &str) -> Result<(), HubError> {
        let scope = coop_registry::for_skill(skill).map_err(|e| HubError::BadRequest {
            code: -32602,
            message: e.to_string(),
        })?;
        let decision = auth.principal.decide_scope(scope, auth.proof);
        crate::models::audit_decision("a2a.overlay.port", &decision);
        if decision.allowed {
            Ok(())
        } else {
            let reason = decision.reason.map(|r| r.as_str()).unwrap_or("denied");
            Err(HubError::Auth {
                status: axum::http::StatusCode::FORBIDDEN,
                code: -32003,
                message: format!("403 Forbidden: {reason}"),
            })
        }
    }

    fn ensure_same_fleet(&self, left: &str, right: &str) -> Result<(), HubError> {
        if left == right {
            return Ok(());
        }
        let fleets = self
            .fleets
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if fleets.is_empty() && super::dev_open_fleets() {
            return Ok(());
        }
        let shared = fleets.iter().any(|fleet| {
            fleet.is_active() && fleet.contains_active(left) && fleet.contains_active(right)
        });
        if shared {
            Ok(())
        } else {
            Err(HubError::Auth {
                status: axum::http::StatusCode::FORBIDDEN,
                code: -32003,
                message: format!(
                    "403 Forbidden: overlay port `{right}` is not on the same fleet as `{left}`"
                ),
            })
        }
    }
}

struct PopFrame<'a>(&'a Mutex<Vec<(String, String)>>);

impl Drop for PopFrame<'_> {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop();
    }
}

struct HubPorts<'a> {
    hub: &'a HubService,
    auth: &'a AuthContext,
    overlay_agent: &'a str,
    req: &'a JsonRpcRequest,
    stack: &'a Mutex<Vec<(String, String)>>,
    nested_error: Mutex<Option<HubError>>,
}

#[async_trait]
impl PortHost for HubPorts<'_> {
    async fn call_port(
        &self,
        _port: &str,
        target: &PortTarget,
        state: &Map<String, Value>,
    ) -> Result<Value, RunError> {
        self.hub
            .invoke_port(
                self.auth,
                self.overlay_agent,
                self.req,
                target,
                state,
                self.stack,
            )
            .await
            .map_err(|e| {
                let msg = e.to_string();
                *self
                    .nested_error
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(e);
                RunError::Failed(msg)
            })
    }
}

fn hop_state(req: &JsonRpcRequest) -> Map<String, Value> {
    match message_from_params(&req.params).data_value() {
        Some(Value::Object(map)) => map,
        Some(other) => {
            let mut map = Map::new();
            map.insert("input".into(), other);
            map
        }
        None => Map::new(),
    }
}

fn port_request(
    req: &JsonRpcRequest,
    target: &PortTarget,
    state: &Map<String, Value>,
) -> JsonRpcRequest {
    let mut params = req.params.clone();
    if let Some(obj) = params.as_object_mut() {
        obj.insert("skill".into(), json!(target.skill));
        obj.insert("target_agent".into(), json!(target.agent));
        obj.insert(
            "message".into(),
            json!({
                "role": "user",
                "parts": [{ "kind": "data", "data": state }],
            }),
        );
    }
    JsonRpcRequest {
        jsonrpc: req.jsonrpc.clone(),
        id: req.id.clone(),
        method: req.method.clone(),
        params,
    }
}

fn artifact_data(result: Value) -> Value {
    result.pointer("/artifact/data").cloned().unwrap_or(result)
}
