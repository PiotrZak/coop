//! In-hub `procurement-orchestrator` — **demo-only** sequencer (not Process BC).
//! Hop tables come from shared `coop-recipes`.

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::models::{
    message_from_params, task_with_status, Artifact, JsonRpcRequest, JsonRpcResponse, Message,
    TaskStatus,
};
use anyhow::{bail, Result};
use coop_recipes::skill_meta::classify_payload;
use coop_recipes::{
    build_tool_args, extract_data_items, is_write_skill, item_arg_value, resolve_sequence,
    tenant_from_data, SequenceHop, FOREACH_CAP,
};
use coop_registry::AgentBackendConfig;
use serde_json::{json, Value};

pub struct ProcurementOrchestrator {
    cfg: AgentBackendConfig,
    siblings: AgentRegistry,
}

impl ProcurementOrchestrator {
    pub fn new(cfg: AgentBackendConfig, siblings: AgentRegistry) -> Self {
        Self { cfg, siblings }
    }

    fn shared_data(payload: &Value) -> Value {
        if let Some(shared) = payload.get("data") {
            return shared.clone();
        }
        match payload {
            Value::Object(map) => {
                let mut out = map.clone();
                for k in [
                    "sequence",
                    "steps",
                    "data",
                    "dry_run",
                    "on",
                    "event",
                    "forward_prior",
                    "allow_writes",
                    "allow_stubs",
                    "stop_on_error",
                ] {
                    out.remove(k);
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }

    /// Peel MCP `tools/call` payload from a hop's stored `result` (Task / artifact).
    fn mcp_tool_payload(hop: &Value) -> Option<Value> {
        let data = hop
            .pointer("/result/artifact/data")
            .or_else(|| hop.pointer("/artifact/data"))
            .or_else(|| hop.get("result"))?;
        if let Some(s) = data
            .pointer("/structuredContent/result")
            .and_then(|v| v.as_str())
        {
            if let Ok(v) = serde_json::from_str::<Value>(s) {
                return Some(v);
            }
        }
        if let Some(text) = data.pointer("/content/0/text").and_then(|t| t.as_str()) {
            if let Ok(v) = serde_json::from_str::<Value>(text) {
                return Some(v);
            }
        }
        Some(data.clone())
    }

    fn hop_is_error(resp_result: &Value) -> Option<String> {
        let data = resp_result
            .pointer("/artifact/data")
            .or_else(|| resp_result.get("data"))
            .unwrap_or(resp_result);
        if data.get("isError").and_then(|v| v.as_bool()) == Some(true) {
            let msg = data
                .pointer("/content/0/text")
                .and_then(|t| t.as_str())
                .unwrap_or("tool returned isError");
            return Some(msg.to_string());
        }
        None
    }

    fn find_prior<'a>(prior: &'a [Value], hop_id: &str) -> Option<&'a Value> {
        prior
            .iter()
            .find(|h| h.get("id").and_then(|v| v.as_str()) == Some(hop_id))
    }

    fn foreach_items(prior: &[Value], hop: &SequenceHop) -> Result<Vec<Value>, String> {
        let spec = hop
            .foreach
            .as_ref()
            .ok_or_else(|| "no foreach".to_string())?;
        let prev = Self::find_prior(prior, &spec.prior_hop).ok_or_else(|| {
            format!(
                "foreach prior hop `{}` not found or not yet run",
                spec.prior_hop
            )
        })?;
        if prev.get("status").and_then(|v| v.as_str()) != Some("ok") {
            return Err(format!(
                "foreach prior hop `{}` status is not ok",
                spec.prior_hop
            ));
        }
        let payload = Self::mcp_tool_payload(prev).unwrap_or(json!({}));
        let items = extract_data_items(&payload);
        let max = spec.max.min(FOREACH_CAP);
        let mut out = Vec::new();
        for item in items.into_iter().take(max) {
            let Some(val) = item_arg_value(&item, &spec.item_field) else {
                continue;
            };
            out.push(json!({ spec.item_arg.clone(): val }));
        }
        if out.is_empty() {
            return Err(format!(
                "foreach `{}`: no items with field `{}` from hop `{}`",
                hop.id, spec.item_field, spec.prior_hop
            ));
        }
        Ok(out)
    }

    fn hop_data(
        payload: &Value,
        hop: &SequenceHop,
        prior: &[Value],
        item: Option<&Value>,
    ) -> Result<Value, String> {
        let shared = if let Some(steps) = payload.get("steps") {
            if let Some(by_id) = steps.get(&hop.id) {
                by_id.clone()
            } else if let Some(by_skill) = steps.get(&hop.skill) {
                by_skill.clone()
            } else {
                Self::shared_data(payload)
            }
        } else {
            Self::shared_data(payload)
        };

        let mut args = build_tool_args(&hop.skill, &shared, item)?;
        // Keep tenant for MCP adapter (stripped before tools/call).
        if let Some(t) = tenant_from_data(&shared) {
            if let Some(obj) = args.as_object_mut() {
                obj.insert("tenant_id".into(), json!(t));
                obj.insert("tenantId".into(), json!(t));
            }
        }

        let forward = payload
            .get("forward_prior")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if forward && !prior.is_empty() {
            if let Some(obj) = args.as_object_mut() {
                let summary: Vec<Value> = prior
                    .iter()
                    .map(|r| {
                        json!({
                            "id": r.get("id"),
                            "target_agent": r.get("target_agent"),
                            "skill": r.get("skill"),
                            "status": r.get("status"),
                            "error": r.get("error"),
                            "quality": r.get("quality"),
                        })
                    })
                    .collect();
                obj.insert("prior_hops".into(), json!(summary));
            }
        }
        Ok(args)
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

    async fn dispatch_one(
        &self,
        req: &JsonRpcRequest,
        payload: &Value,
        hop: &SequenceHop,
        prior: &[Value],
        item: Option<&Value>,
        child_id: &str,
    ) -> Value {
        let data = match Self::hop_data(payload, hop, prior, item) {
            Ok(d) => d,
            Err(e) => {
                return json!({
                    "id": child_id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": "error",
                    "error": e,
                    "quality": "failed",
                });
            }
        };

        let agent = match self.siblings.resolve(Some(&hop.target_agent), &hop.skill) {
            Ok(a) => a,
            Err(e) => {
                return json!({
                    "id": child_id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": "error",
                    "error": e,
                    "quality": "failed",
                });
            }
        };

        let child = Self::child_request(req, hop, data);
        match agent.dispatch_skill(&hop.skill, &child).await {
            Ok(resp) => {
                let result = resp.result.clone().unwrap_or(json!(null));
                if let Some(err) = Self::hop_is_error(&result) {
                    json!({
                        "id": child_id,
                        "target_agent": hop.target_agent,
                        "skill": hop.skill,
                        "status": "error",
                        "error": err,
                        "result": result,
                        "quality": "failed",
                    })
                } else {
                    let tool = result
                        .pointer("/artifact/data")
                        .cloned()
                        .unwrap_or(result.clone());
                    let quality = classify_payload(&hop.skill, &tool);
                    let status = if quality == "stubbed" {
                        "stubbed"
                    } else {
                        "ok"
                    };
                    json!({
                        "id": child_id,
                        "target_agent": hop.target_agent,
                        "skill": hop.skill,
                        "status": status,
                        "result": result,
                        "quality": quality,
                    })
                }
            }
            Err(e) => json!({
                "id": child_id,
                "target_agent": hop.target_agent,
                "skill": hop.skill,
                "status": "error",
                "error": e.to_string(),
                "quality": "failed",
            }),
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
        let allow_writes = payload
            .get("allow_writes")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        // Default true for local/compose; set false for prod tenant journeys.
        let allow_stubs = payload
            .get("allow_stubs")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let stop_on_error = payload
            .get("stop_on_error")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let mut results = Vec::new();
        let mut awaiting_human = None;
        let mut failed_hops = Vec::new();

        for hop in &resolved.hops {
            if hop.human_gate {
                let status = if dry_run {
                    "planned_human_gate"
                } else {
                    "awaiting_human"
                };
                results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": status,
                }));
                if !dry_run {
                    awaiting_human = Some(hop.id.clone());
                    break;
                }
                continue;
            }

            let is_write = hop.write || is_write_skill(&hop.skill);
            if is_write && !dry_run && !allow_writes {
                // Write gate → awaiting_human (not a hard failure / partial).
                results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": "awaiting_human",
                    "error": "write skill requires dry_run:true or allow_writes:true",
                    "quality": "awaiting_approval",
                }));
                awaiting_human = Some(hop.id.clone());
                break;
            }

            if dry_run {
                let present = self.siblings.get(&hop.target_agent).is_some();
                results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "write": is_write,
                    "foreach": hop.foreach.is_some(),
                    "status": if present { "planned" } else { "planned_missing_agent" },
                }));
                continue;
            }

            if hop.foreach.is_some() {
                match Self::foreach_items(&results, hop) {
                    Ok(items) => {
                        let mut child_results = Vec::new();
                        let mut any_err = false;
                        let mut any_stub = false;
                        let mut consecutive_same: Option<(String, u32)> = None;
                        let mut skipped = 0u32;
                        for (i, item) in items.iter().enumerate() {
                            let cid = format!("{}[{i}]", hop.id);
                            if consecutive_same.as_ref().is_some_and(|(_, n)| *n >= 2) {
                                child_results.push(json!({
                                    "id": cid,
                                    "target_agent": hop.target_agent,
                                    "skill": hop.skill,
                                    "status": "skipped",
                                    "error": "skipped_after_systematic_failure",
                                    "quality": "failed",
                                }));
                                skipped += 1;
                                continue;
                            }
                            let row = self
                                .dispatch_one(req, &payload, hop, &results, Some(item), &cid)
                                .await;
                            let st = row.get("status").and_then(|v| v.as_str()).unwrap_or("");
                            if st == "error" {
                                any_err = true;
                                failed_hops.push(cid.clone());
                                let sig = row
                                    .get("error")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("error")
                                    .to_string();
                                consecutive_same = match consecutive_same {
                                    Some((prev, n)) if prev == sig => Some((sig, n + 1)),
                                    _ => Some((sig, 1)),
                                };
                            } else if st == "stubbed" {
                                any_stub = true;
                                consecutive_same = None;
                                if !allow_stubs {
                                    any_err = true;
                                    failed_hops.push(cid.clone());
                                }
                            } else {
                                consecutive_same = None;
                            }
                            child_results.push(row);
                        }
                        let status = if any_err {
                            "partial"
                        } else if any_stub {
                            "stubbed"
                        } else {
                            "ok"
                        };
                        results.push(json!({
                            "id": hop.id,
                            "target_agent": hop.target_agent,
                            "skill": hop.skill,
                            "status": status,
                            "foreach": true,
                            "items": child_results.len(),
                            "skipped": skipped,
                            "results": child_results,
                            "quality": if any_err {
                                "failed"
                            } else if any_stub {
                                "stubbed"
                            } else {
                                "real"
                            },
                        }));
                        if any_err && stop_on_error {
                            break;
                        }
                    }
                    Err(e) => {
                        results.push(json!({
                            "id": hop.id,
                            "target_agent": hop.target_agent,
                            "skill": hop.skill,
                            "status": "error",
                            "error": e,
                            "quality": "failed",
                        }));
                        failed_hops.push(hop.id.clone());
                        if stop_on_error {
                            break;
                        }
                    }
                }
                continue;
            }

            let row = self
                .dispatch_one(req, &payload, hop, &results, None, &hop.id)
                .await;
            let st = row.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if st == "error" || st == "partial" {
                failed_hops.push(hop.id.clone());
                results.push(row);
                if stop_on_error {
                    break;
                }
            } else if st == "stubbed" {
                if !allow_stubs {
                    failed_hops.push(hop.id.clone());
                }
                results.push(row);
                if !allow_stubs && stop_on_error {
                    break;
                }
            } else {
                results.push(row);
            }
        }

        let quality = quality_report(&results);
        let (state, ok, partial) =
            derive_run_state(&results, &failed_hops, awaiting_human.as_ref());

        Ok(json!({
            "orchestrator": self.cfg.id,
            "on": resolved.on,
            "next": resolved.next,
            "dry_run": dry_run,
            "allow_stubs": allow_stubs,
            "state": state,
            "ok": ok,
            "partial": partial,
            "failed_hops": failed_hops,
            "awaiting_human": awaiting_human,
            "quality": quality,
            "hops": results,
        }))
    }
}

fn quality_report(hops: &[Value]) -> Value {
    let mut real = 0;
    let mut empty = 0;
    let mut stubbed = 0;
    let mut failed = 0;
    let mut awaiting_approval = 0;
    let mut skipped = 0;
    for h in hops {
        // Count foreach children when present.
        if let Some(children) = h.get("results").and_then(|v| v.as_array()) {
            for c in children {
                tally_hop(
                    c,
                    &mut real,
                    &mut empty,
                    &mut stubbed,
                    &mut failed,
                    &mut awaiting_approval,
                    &mut skipped,
                );
            }
            continue;
        }
        tally_hop(
            h,
            &mut real,
            &mut empty,
            &mut stubbed,
            &mut failed,
            &mut awaiting_approval,
            &mut skipped,
        );
    }
    let accounted = real + stubbed + failed + awaiting_approval + skipped;
    let fully_real = stubbed == 0 && failed == 0 && awaiting_approval == 0 && real > 0;
    let summary = format!(
        "{real} of {accounted} hops real, {stubbed} stubbed, {failed} failed, {awaiting_approval} awaiting approval"
    );
    json!({
        "real": real,
        "empty": empty,
        "stubbed": stubbed,
        "failed": failed,
        "awaiting_approval": awaiting_approval,
        "skipped": skipped,
        "fully_real": fully_real,
        "summary": summary,
        "total_hops": hops.len(),
    })
}

fn tally_hop(
    h: &Value,
    real: &mut u32,
    empty: &mut u32,
    stubbed: &mut u32,
    failed: &mut u32,
    awaiting_approval: &mut u32,
    skipped: &mut u32,
) {
    match h.get("quality").and_then(|v| v.as_str()).unwrap_or("") {
        "real" => *real += 1,
        "empty" => {
            *empty += 1;
            *stubbed += 1;
        }
        "stubbed" => *stubbed += 1,
        "failed" => *failed += 1,
        "awaiting_approval" => *awaiting_approval += 1,
        _ => match h.get("status").and_then(|v| v.as_str()) {
            Some("ok") => *real += 1,
            Some("stubbed") => *stubbed += 1,
            Some("skipped") => *skipped += 1,
            Some("awaiting_human") => *awaiting_approval += 1,
            Some("error") | Some("blocked_write") | Some("partial") => *failed += 1,
            _ => {}
        },
    }
}

/// Run-level honesty: completed / completed_with_warnings / partial / failed / awaiting_human.
fn derive_run_state(
    results: &[Value],
    failed_hops: &[String],
    awaiting: Option<&String>,
) -> (&'static str, bool, bool) {
    if awaiting.is_some() {
        return ("awaiting_human", false, false);
    }
    let has_real_ok = results.iter().any(|h| {
        h.get("status").and_then(|v| v.as_str()) == Some("ok")
            || h.get("results")
                .and_then(|v| v.as_array())
                .is_some_and(|cs| {
                    cs.iter()
                        .any(|c| c.get("status").and_then(|v| v.as_str()) == Some("ok"))
                })
    });
    let has_stub = results.iter().any(|h| {
        h.get("status").and_then(|v| v.as_str()) == Some("stubbed")
            || h.get("quality").and_then(|v| v.as_str()) == Some("stubbed")
            || h.get("results")
                .and_then(|v| v.as_array())
                .is_some_and(|cs| {
                    cs.iter()
                        .any(|c| c.get("status").and_then(|v| v.as_str()) == Some("stubbed"))
                })
    });
    if failed_hops.is_empty() {
        if has_stub {
            return ("completed_with_warnings", true, false);
        }
        return ("completed", true, false);
    }
    if has_real_ok {
        return ("partial", false, true);
    }
    ("failed", false, false)
}

fn task_status_for_state(state: &str) -> TaskStatus {
    match state {
        "awaiting_human" => TaskStatus::InputRequired,
        "failed" | "partial" => TaskStatus::Failed,
        _ => TaskStatus::Completed,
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
            let state = data
                .get("state")
                .and_then(|v| v.as_str())
                .unwrap_or("completed");
            let task = task_with_status(
                skill,
                task_status_for_state(state),
                Artifact {
                    name: skill.into(),
                    mime_type: "application/json".into(),
                    data,
                },
                Message {
                    role: "agent".into(),
                    parts: vec![],
                },
            );
            Ok(JsonRpcResponse::ok(req.id.clone(), json!(task)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::completed_task;
    use coop_registry::{AgentBackendKind, AuthStyle, SkillRoute};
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

    /// Returns MCP-shaped isError payload.
    struct ErrorMcpBackend {
        cfg: AgentBackendConfig,
    }

    impl AgentBackend for ErrorMcpBackend {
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
                let task = completed_task(
                    skill,
                    Artifact {
                        name: skill.into(),
                        mime_type: "application/json".into(),
                        data: json!({
                            "content": [{"type":"text","text":"Error executing tool: missing id"}],
                            "isError": true
                        }),
                    },
                    Message {
                        role: "agent".into(),
                        parts: vec![],
                    },
                );
                Ok(JsonRpcResponse::ok(req.id.clone(), json!(task)))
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
    async fn marks_is_error_hop_as_error_and_partial() {
        let siblings = AgentRegistry::new(vec![
            Arc::new(NoopBackend {
                cfg: stub_cfg("mcp-lindle", &["list-all-suppliers"]),
            }),
            Arc::new(ErrorMcpBackend {
                cfg: stub_cfg("mcp-bad", &["vendor-risk-analysis"]),
            }),
        ]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "data": {"vendor_name": "Acme"},
                    "sequence": [
                        {"id":"a","target_agent":"mcp-lindle","skill":"list-all-suppliers"},
                        {"id":"b","target_agent":"mcp-bad","skill":"vendor-risk-analysis"}
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let task = resp.result.unwrap();
        let data = task["artifact"]["data"].clone();
        assert_eq!(data["hops"][0]["status"], "ok");
        assert_eq!(data["hops"][1]["status"], "error");
        assert_eq!(data["ok"], false);
        assert_eq!(data["partial"], true);
        assert_eq!(data["state"], "partial");
        assert_eq!(task["status"], "failed");
        assert!(data["failed_hops"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "b"));
    }

    #[tokio::test]
    async fn blocks_write_without_allow_writes() {
        let siblings = AgentRegistry::new(vec![Arc::new(NoopBackend {
            cfg: stub_cfg("mcp-zavora-proc", &["rfq_create"]),
        })]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "sequence": [
                        {"id":"w","target_agent":"mcp-zavora-proc","skill":"rfq_create"}
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let task = resp.result.unwrap();
        let data = task["artifact"]["data"].clone();
        assert_eq!(data["hops"][0]["status"], "awaiting_human");
        assert_eq!(data["state"], "awaiting_human");
        assert_eq!(data["awaiting_human"], "w");
        assert_eq!(data["ok"], false);
        assert_eq!(task["status"], "input_required");
    }

    #[tokio::test]
    async fn missing_required_arg_fails_before_call() {
        let siblings = AgentRegistry::new(vec![Arc::new(NoopBackend {
            cfg: stub_cfg("mcp-lindle", &["vendor-risk-analysis"]),
        })]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "data": {"tenant_id": "acme"},
                    "sequence": [
                        {"id":"v","target_agent":"mcp-lindle","skill":"vendor-risk-analysis"}
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let data = resp.result.unwrap()["artifact"]["data"].clone();
        assert_eq!(data["hops"][0]["status"], "error");
        assert!(data["hops"][0]["error"]
            .as_str()
            .unwrap()
            .contains("vendor_name"));
    }

    struct CapturingBackend {
        cfg: AgentBackendConfig,
        last_data: Arc<std::sync::Mutex<Option<Value>>>,
    }

    impl AgentBackend for CapturingBackend {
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
                let msg = message_from_params(&req.params);
                *self.last_data.lock().unwrap() = msg.data_value();
                Ok(JsonRpcResponse::ok(
                    req.id.clone(),
                    json!({ "echo_skill": skill, "agent": self.cfg.id }),
                ))
            })
        }
    }

    #[tokio::test]
    async fn maps_pipeworx_args_and_forwards_prior() {
        let pipe = Arc::new(CapturingBackend {
            cfg: stub_cfg("pipeworx", &["oc_tender_search"]),
            last_data: Arc::new(std::sync::Mutex::new(None)),
        });
        let captured = pipe.last_data.clone();
        let siblings = AgentRegistry::new(vec![
            Arc::new(NoopBackend {
                cfg: stub_cfg("mcp-lindle", &["list-all-suppliers"]),
            }),
            pipe,
        ]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "data": {"tenant_id": "acme", "days_ahead": 90, "query": "it", "limit": 5, "junk": true},
                    "sequence": [
                        {"id":"0.pull.suppliers","target_agent":"mcp-lindle","skill":"list-all-suppliers"},
                        {"id":"0.push.ocds","target_agent":"pipeworx","skill":"oc_tender_search"}
                    ]
                }}]}
            }),
        };
        orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let data = captured.lock().unwrap().clone().unwrap();
        assert_eq!(data["tenant_id"], "acme");
        assert_eq!(data["days"], 90);
        assert!(data.get("days_ahead").is_none());
        assert!(data.get("junk").is_none());
        assert_eq!(data["prior_hops"][0]["id"], "0.pull.suppliers");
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

    /// Returns stub-shaped MCP payload (`ok:server:tool` text).
    struct StubMcpBackend {
        cfg: AgentBackendConfig,
    }

    impl AgentBackend for StubMcpBackend {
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
                let task = completed_task(
                    skill,
                    Artifact {
                        name: skill.into(),
                        mime_type: "application/json".into(),
                        data: json!({
                            "content": [{"type":"text","text": format!("ok:{}:{skill}", self.cfg.id)}],
                        }),
                    },
                    Message {
                        role: "agent".into(),
                        parts: vec![],
                    },
                );
                Ok(JsonRpcResponse::ok(req.id.clone(), json!(task)))
            })
        }
    }

    #[tokio::test]
    async fn stubbed_hop_never_status_ok() {
        let siblings = AgentRegistry::new(vec![Arc::new(StubMcpBackend {
            cfg: stub_cfg("mcp-enterprise-proc", &["spend_concentration"]),
        })]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "sequence": [
                        {"id":"s","target_agent":"mcp-enterprise-proc","skill":"spend_concentration"}
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let data = resp.result.unwrap()["artifact"]["data"].clone();
        assert_eq!(data["hops"][0]["status"], "stubbed");
        assert_eq!(data["hops"][0]["quality"], "stubbed");
        assert_eq!(data["state"], "completed_with_warnings");
        assert_eq!(data["ok"], true);
        assert_eq!(data["quality"]["fully_real"], false);
    }

    #[tokio::test]
    async fn allow_stubs_false_fails_stubbed_hops() {
        let siblings = AgentRegistry::new(vec![Arc::new(StubMcpBackend {
            cfg: stub_cfg("mcp-enterprise-proc", &["spend_concentration"]),
        })]);
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data":{
                    "allow_stubs": false,
                    "sequence": [
                        {"id":"s","target_agent":"mcp-enterprise-proc","skill":"spend_concentration"}
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let task = resp.result.unwrap();
        let data = task["artifact"]["data"].clone();
        assert_eq!(data["hops"][0]["status"], "stubbed");
        assert_eq!(data["ok"], false);
        assert_eq!(data["state"], "failed");
        assert_eq!(task["status"], "failed");
    }

    #[tokio::test]
    async fn foreach_circuit_breaker_skips_after_two_same_errors() {
        struct ListBackend {
            cfg: AgentBackendConfig,
        }
        impl AgentBackend for ListBackend {
            fn config(&self) -> &AgentBackendConfig {
                &self.cfg
            }
            fn ensure_ready(
                &self,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>>
            {
                Box::pin(async { Ok(()) })
            }
            fn dispatch_skill<'a>(
                &'a self,
                skill: &'a str,
                req: &'a JsonRpcRequest,
            ) -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<JsonRpcResponse>> + Send + 'a>,
            > {
                Box::pin(async move {
                    let items = json!([
                        {"vendor_name":"A"},
                        {"vendor_name":"B"},
                        {"vendor_name":"C"},
                        {"vendor_name":"D"}
                    ]);
                    let task = completed_task(
                        skill,
                        Artifact {
                            name: skill.into(),
                            mime_type: "application/json".into(),
                            data: json!({
                                "content": [{"type":"text","text": items.to_string()}],
                            }),
                        },
                        Message {
                            role: "agent".into(),
                            parts: vec![],
                        },
                    );
                    Ok(JsonRpcResponse::ok(req.id.clone(), json!(task)))
                })
            }
        }
        let siblings = AgentRegistry::new(vec![
            Arc::new(ListBackend {
                cfg: stub_cfg("mcp-lindle", &["list-all-suppliers"]),
            }),
            Arc::new(ErrorMcpBackend {
                cfg: stub_cfg("mcp-bad", &["vendor-risk-analysis"]),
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
                        {"id":"list","target_agent":"mcp-lindle","skill":"list-all-suppliers"},
                        {
                            "id":"risk",
                            "target_agent":"mcp-bad",
                            "skill":"vendor-risk-analysis",
                            "foreach": {
                                "prior_hop": "list",
                                "item_field": "vendor_name",
                                "item_arg": "vendor_name",
                                "max": 10
                            }
                        }
                    ]
                }}]}
            }),
        };
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let data = resp.result.unwrap()["artifact"]["data"].clone();
        let children = data["hops"][1]["results"].as_array().unwrap();
        assert!(children.len() >= 3);
        let skipped = children
            .iter()
            .filter(|c| c.get("status") == Some(&json!("skipped")))
            .count();
        assert!(
            skipped >= 1,
            "expected circuit breaker skips, got {children:?}"
        );
    }

    #[test]
    fn skill_meta_reexport() {
        assert!(is_write_skill("rfq_create"));
    }
}
