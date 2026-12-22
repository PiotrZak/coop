//! In-hub `procurement-orchestrator` — **demo-only** sequencer (not Process BC).
//! Hop tables come from shared `coop-recipes`.

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::models::{
    message_from_params, task_with_status, Artifact, JsonRpcRequest, JsonRpcResponse, Message,
    TaskStatus,
};
use anyhow::{bail, Result};
use coop_recipes::{
    build_tool_args, classify_payload, derive_run_state, extract_data_items, hop_is_error,
    item_arg_value, mcp_tool_payload, quality_report, resolve_sequence,
    summarize_hops, tenant_from_data, HopQuality, HopStatus, RunState, SequenceHop, FOREACH_CAP,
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

    /// Sequencer / A2A control fields — not hop tool args.
    const CONTROL_KEYS: &'static [&'static str] = &[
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
    ];

    fn shared_data(payload: &Value) -> Value {
        if let Some(shared) = payload.get("data") {
            return shared.clone();
        }
        match payload {
            Value::Object(map) => {
                let mut out = map.clone();
                for k in Self::CONTROL_KEYS {
                    out.remove(*k);
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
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
        if HopStatus::from_value(prev) != Some(HopStatus::Ok) {
            return Err(format!(
                "foreach prior hop `{}` status is not ok",
                spec.prior_hop
            ));
        }
        let payload = mcp_tool_payload(prev).unwrap_or(json!({}));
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
        // One tenant key; Lindle HTTP maps snake→camel at the adapter.
        if let Some(t) = tenant_from_data(&shared) {
            if let Some(obj) = args.as_object_mut() {
                obj.entry("tenant_id".to_string())
                    .or_insert_with(|| json!(t));
            }
        }

        let forward = payload
            .get("forward_prior")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if forward && !prior.is_empty() {
            if let Some(obj) = args.as_object_mut() {
                obj.insert("prior_hops".into(), json!(summarize_hops(prior)));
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

    fn hop_fail(hop: &SequenceHop, id: &str, err: impl ToString) -> Value {
        json!({
            "id": id,
            "target_agent": hop.target_agent,
            "skill": hop.skill,
            "status": HopStatus::Error.as_str(),
            "error": err.to_string(),
            "quality": HopQuality::Failed.as_str(),
        })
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
            Err(e) => return Self::hop_fail(hop, child_id, e),
        };
        let agent = match self.siblings.resolve(Some(&hop.target_agent), &hop.skill) {
            Ok(a) => a,
            Err(e) => return Self::hop_fail(hop, child_id, e),
        };
        let child = Self::child_request(req, hop, data);
        match agent.dispatch_skill(&hop.skill, &child).await {
            Ok(resp) => {
                let result = resp.result.clone().unwrap_or(json!(null));
                if let Some(err) = hop_is_error(&result) {
                    let mut row = Self::hop_fail(hop, child_id, err);
                    row.as_object_mut().unwrap().insert("result".into(), result);
                    row
                } else {
                    let tool = result
                        .pointer("/artifact/data")
                        .cloned()
                        .unwrap_or(result.clone());
                    let quality = classify_payload(&hop.skill, &tool);
                    json!({
                        "id": child_id,
                        "target_agent": hop.target_agent,
                        "skill": hop.skill,
                        "status": quality.to_hop_status().as_str(),
                        "result": result,
                        "quality": quality.as_str(),
                    })
                }
            }
            Err(e) => Self::hop_fail(hop, child_id, e),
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
                results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": if dry_run { "planned_human_gate" } else { HopStatus::AwaitingHuman.as_str() },
                }));
                if !dry_run {
                    awaiting_human = Some(hop.id.clone());
                    break;
                }
                continue;
            }

            let is_write = hop.write;
            if is_write && !dry_run && !allow_writes {
                results.push(json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "status": HopStatus::AwaitingHuman.as_str(),
                    "error": "write skill requires dry_run:true or allow_writes:true",
                    "quality": HopQuality::AwaitingApproval.as_str(),
                }));
                awaiting_human = Some(hop.id.clone());
                break;
            }

            if dry_run {
                // Plan honestly: agent connected AND it advertises the skill
                // (a connected agent without the skill fails the same way a live run does).
                let agent = self.siblings.get(&hop.target_agent);
                let (status, error) = match &agent {
                    None => ("planned_missing_agent", None),
                    Some(a) if !a.config().supports(&hop.skill) => (
                        "planned_unsupported_skill",
                        Some(format!(
                            "agent `{}` does not support skill `{}`",
                            hop.target_agent, hop.skill
                        )),
                    ),
                    Some(_) => ("planned", None),
                };
                let mut row = json!({
                    "id": hop.id,
                    "target_agent": hop.target_agent,
                    "skill": hop.skill,
                    "write": is_write,
                    "foreach": hop.foreach.is_some(),
                    "status": status,
                });
                if let Some(e) = error {
                    row["error"] = json!(e);
                }
                results.push(row);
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
                                    "status": HopStatus::Skipped.as_str(),
                                    "error": "skipped_after_systematic_failure",
                                    "quality": HopQuality::Failed.as_str(),
                                }));
                                skipped += 1;
                                continue;
                            }
                            let row = self
                                .dispatch_one(req, &payload, hop, &results, Some(item), &cid)
                                .await;
                            let st = HopStatus::from_value(&row);
                            if st == Some(HopStatus::Error) {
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
                            } else if st == Some(HopStatus::Stubbed) {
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
                        let (status, quality) = if any_err {
                            (HopStatus::Partial, HopQuality::Failed)
                        } else if any_stub {
                            (HopStatus::Stubbed, HopQuality::Stubbed)
                        } else {
                            (HopStatus::Ok, HopQuality::Real)
                        };
                        results.push(json!({
                            "id": hop.id,
                            "target_agent": hop.target_agent,
                            "skill": hop.skill,
                            "status": status.as_str(),
                            "foreach": true,
                            "items": child_results.len(),
                            "skipped": skipped,
                            "results": child_results,
                            "quality": quality.as_str(),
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
                            "status": HopStatus::Error.as_str(),
                            "error": e,
                            "quality": HopQuality::Failed.as_str(),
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
            let st = HopStatus::from_value(&row);
            if matches!(st, Some(HopStatus::Error | HopStatus::Partial)) {
                failed_hops.push(hop.id.clone());
                results.push(row);
                if stop_on_error {
                    break;
                }
            } else if st == Some(HopStatus::Stubbed) {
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
        let state = derive_run_state(&results, &failed_hops, awaiting_human.as_ref());

        Ok(json!({
            "orchestrator": self.cfg.id,
            "on": resolved.on,
            "next": resolved.next,
            "dry_run": dry_run,
            "allow_stubs": allow_stubs,
            "state": state.as_str(),
            "ok": state.ok(),
            "partial": state.partial(),
            "failed_hops": failed_hops,
            "awaiting_human": awaiting_human,
            "quality": quality,
            "hops": results,
        }))
    }
}

fn task_status_for_run_state(state: RunState) -> TaskStatus {
    match state {
        RunState::AwaitingHuman => TaskStatus::InputRequired,
        RunState::Failed | RunState::Partial => TaskStatus::Failed,
        RunState::Completed | RunState::CompletedWithWarnings => TaskStatus::Completed,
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
                .and_then(RunState::parse)
                .unwrap_or(RunState::Completed);
            let task = task_with_status(
                skill,
                task_status_for_run_state(state),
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

    #[derive(Clone)]
    enum MockKind {
        Echo,
        Error,
        Stub,
        List,
        Capture(Arc<std::sync::Mutex<Option<Value>>>),
    }

    struct MockBackend {
        cfg: AgentBackendConfig,
        kind: MockKind,
    }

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

    fn mock(id: &str, skills: &[&str], kind: MockKind) -> Arc<MockBackend> {
        Arc::new(MockBackend {
            cfg: stub_cfg(id, skills),
            kind,
        })
    }

    fn mcp_task(skill: &str, data: Value) -> Value {
        json!(completed_task(
            skill,
            Artifact {
                name: skill.into(),
                mime_type: "application/json".into(),
                data,
            },
            Message {
                role: "agent".into(),
                parts: vec![],
            },
        ))
    }

    impl AgentBackend for MockBackend {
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
                let body = match &self.kind {
                    MockKind::Echo => json!({ "echo_skill": skill, "agent": self.cfg.id }),
                    MockKind::Capture(slot) => {
                        *slot.lock().unwrap() = message_from_params(&req.params).data_value();
                        json!({ "echo_skill": skill, "agent": self.cfg.id })
                    }
                    MockKind::Error => mcp_task(
                        skill,
                        json!({"content":[{"type":"text","text":"Error executing tool: missing id"}],"isError":true}),
                    ),
                    MockKind::Stub => mcp_task(
                        skill,
                        json!({"content":[{"type":"text","text": format!("ok:{}:{skill}", self.cfg.id)}]}),
                    ),
                    MockKind::List => {
                        let items = json!([
                            {"vendor_name":"A"},{"vendor_name":"B"},
                            {"vendor_name":"C"},{"vendor_name":"D"}
                        ]);
                        mcp_task(
                            skill,
                            json!({"content":[{"type":"text","text": items.to_string()}]}),
                        )
                    }
                };
                Ok(JsonRpcResponse::ok(req.id.clone(), body))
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

    fn seq_req(data: Value) -> JsonRpcRequest {
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role":"user","parts":[{"kind":"data","data": data}]}
            }),
        }
    }

    async fn run(siblings: AgentRegistry, data: Value) -> (Value, Value) {
        let resp = orch(siblings)
            .dispatch_skill("procurement.sequence", &seq_req(data))
            .await
            .unwrap();
        let task = resp.result.unwrap();
        let data = task["artifact"]["data"].clone();
        (task, data)
    }

    #[tokio::test]
    async fn dry_run_contract_draft_event() {
        let siblings = AgentRegistry::new(vec![mock(
            "agents-http",
            &["contract.request", "contract.draft", "contract.dpa"],
            MockKind::Echo,
        )]);
        let (_, data) = run(
            siblings,
            json!({"dry_run": true, "on": "contract.pipeline.draft"}),
        )
        .await;
        assert_eq!(data["on"], "contract.pipeline.draft");
        assert_eq!(data["hops"].as_array().unwrap().len(), 4);
        assert_eq!(data["hops"][3]["status"], "planned_human_gate");
    }

    #[tokio::test]
    async fn marks_is_error_hop_as_error_and_partial() {
        let siblings = AgentRegistry::new(vec![
            mock("mcp-lindle", &["list-all-suppliers"], MockKind::Echo),
            mock("mcp-bad", &["vendor-risk-analysis"], MockKind::Error),
        ]);
        let (task, data) = run(
            siblings,
            json!({
                "data": {"vendor_name": "Acme"},
                "sequence": [
                    {"id":"a","target_agent":"mcp-lindle","skill":"list-all-suppliers"},
                    {"id":"b","target_agent":"mcp-bad","skill":"vendor-risk-analysis"}
                ]
            }),
        )
        .await;
        assert_eq!(data["hops"][1]["status"], "error");
        assert_eq!(data["state"], "partial");
        assert_eq!(task["status"], "failed");
    }

    #[tokio::test]
    async fn blocks_write_without_allow_writes() {
        let siblings = AgentRegistry::new(vec![mock(
            "mcp-zavora-proc",
            &["rfq_create"],
            MockKind::Echo,
        )]);
        let (task, data) = run(
            siblings,
            json!({"sequence":[{"id":"w","target_agent":"mcp-zavora-proc","skill":"rfq_create"}]}),
        )
        .await;
        assert_eq!(data["state"], "awaiting_human");
        assert_eq!(task["status"], "input_required");
    }

    #[tokio::test]
    async fn missing_required_arg_fails_before_call() {
        let siblings = AgentRegistry::new(vec![mock(
            "mcp-lindle",
            &["vendor-risk-analysis"],
            MockKind::Echo,
        )]);
        let (_, data) = run(
            siblings,
            json!({
                "data": {"tenant_id": "acme"},
                "sequence": [{"id":"v","target_agent":"mcp-lindle","skill":"vendor-risk-analysis"}]
            }),
        )
        .await;
        assert!(data["hops"][0]["error"]
            .as_str()
            .unwrap()
            .contains("vendor_name"));
    }

    #[tokio::test]
    async fn maps_pipeworx_args_and_forwards_prior() {
        let slot = Arc::new(std::sync::Mutex::new(None));
        let siblings = AgentRegistry::new(vec![
            mock("mcp-lindle", &["list-all-suppliers"], MockKind::Echo),
            mock(
                "pipeworx",
                &["oc_tender_search"],
                MockKind::Capture(slot.clone()),
            ),
        ]);
        run(
            siblings,
            json!({
                "data": {"tenant_id": "acme", "days_ahead": 90, "query": "it", "limit": 5, "junk": true},
                "sequence": [
                    {"id":"0.pull.suppliers","target_agent":"mcp-lindle","skill":"list-all-suppliers"},
                    {"id":"0.push.ocds","target_agent":"pipeworx","skill":"oc_tender_search"}
                ]
            }),
        )
        .await;
        let data = slot.lock().unwrap().clone().unwrap();
        assert_eq!(data["days"], 90);
        assert!(data.get("junk").is_none());
        assert_eq!(data["prior_hops"][0]["id"], "0.pull.suppliers");
    }

    #[tokio::test]
    async fn discover_hop_sends_exa_args_only() {
        let slot = Arc::new(std::sync::Mutex::new(None));
        let siblings = AgentRegistry::new(vec![mock(
            "exa",
            &["web_search_exa", "web_fetch_exa"],
            MockKind::Capture(slot.clone()),
        )]);
        let (_, data) = run(
            siblings,
            json!({
                "data": {"tenant_id": "acme", "query": "Acme Corp company", "numResults": 3, "junk": true},
                "sequence": [{"id":"1.discover","target_agent":"exa","skill":"web_search_exa"}]
            }),
        )
        .await;
        assert_eq!(data["hops"][0]["status"], "ok", "{data}");
        let sent = slot.lock().unwrap().clone().unwrap();
        assert_eq!(sent["query"], "Acme Corp company");
        assert_eq!(sent["numResults"], 3);
        assert!(sent.get("junk").is_none());
    }

    #[tokio::test]
    async fn discover_query_can_come_from_per_hop_steps() {
        // Documented usage: shared `data` has only the tenant; the query is scoped to
        // `1.discover` via `steps`, so other hops (e.g. Pipeworx) never see it.
        let slot = Arc::new(std::sync::Mutex::new(None));
        let siblings = AgentRegistry::new(vec![mock(
            "exa",
            &["web_search_exa"],
            MockKind::Capture(slot.clone()),
        )]);
        let (_, data) = run(
            siblings,
            json!({
                "data": {"tenant_id": "acme"},
                "steps": {"1.discover": {"query": "Acme Corp overview", "numResults": 5}},
                "sequence": [{"id":"1.discover","target_agent":"exa","skill":"web_search_exa"}]
            }),
        )
        .await;
        assert_eq!(data["hops"][0]["status"], "ok", "{data}");
        let sent = slot.lock().unwrap().clone().unwrap();
        assert_eq!(sent["query"], "Acme Corp overview");
        assert_eq!(sent["numResults"], 5);
    }

    #[tokio::test]
    async fn discover_hop_without_query_fails_before_call() {
        let slot = Arc::new(std::sync::Mutex::new(None));
        let siblings = AgentRegistry::new(vec![mock(
            "exa",
            &["web_search_exa"],
            MockKind::Capture(slot.clone()),
        )]);
        let (_, data) = run(
            siblings,
            json!({
                "data": {"tenant_id": "acme"},
                "sequence": [{"id":"1.discover","target_agent":"exa","skill":"web_search_exa"}]
            }),
        )
        .await;
        assert_eq!(data["hops"][0]["status"], "error");
        assert!(data["hops"][0]["error"].as_str().unwrap().contains("query"));
        assert!(slot.lock().unwrap().is_none(), "Exa must not be called");
    }

    #[tokio::test]
    async fn dry_run_flags_connected_agent_missing_the_skill() {
        // Regression: `mas` is connected but has no `clutch.read` route. Dry-run used to
        // report `planned` because it only checked that the agent existed.
        let siblings = AgentRegistry::new(vec![
            mock("mas", &["vote"], MockKind::Echo),
            mock("exa", &["web_search_exa"], MockKind::Echo),
        ]);
        let (_, data) = run(
            siblings,
            json!({
                "dry_run": true,
                "sequence": [
                    {"id":"1.discover","target_agent":"exa","skill":"web_search_exa"},
                    {"id":"bad","target_agent":"mas","skill":"clutch.read"},
                    {"id":"gone","target_agent":"nobody","skill":"x"}
                ]
            }),
        )
        .await;
        assert_eq!(data["hops"][0]["status"], "planned");
        assert_eq!(data["hops"][1]["status"], "planned_unsupported_skill");
        assert!(data["hops"][1]["error"]
            .as_str()
            .unwrap()
            .contains("clutch.read"));
        assert_eq!(data["hops"][2]["status"], "planned_missing_agent");
    }

    #[tokio::test]
    async fn stops_at_human_gate() {
        let siblings = AgentRegistry::new(vec![mock(
            "agents-http",
            &["contract.draft"],
            MockKind::Echo,
        )]);
        let (_, data) = run(
            siblings,
            json!({"sequence":[
                {"id":"1","target_agent":"agents-http","skill":"contract.draft"},
                {"id":"2","target_agent":"human","skill":"human.review","human_gate":true},
                {"id":"3","target_agent":"mas","skill":"vote"}
            ]}),
        )
        .await;
        assert_eq!(data["awaiting_human"], "2");
        assert_eq!(data["hops"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn stubbed_hop_never_status_ok() {
        let siblings = AgentRegistry::new(vec![mock(
            "mcp-enterprise-proc",
            &["spend_concentration"],
            MockKind::Stub,
        )]);
        let (_, data) = run(
            siblings,
            json!({"sequence":[{"id":"s","target_agent":"mcp-enterprise-proc","skill":"spend_concentration"}]}),
        )
        .await;
        assert_eq!(data["hops"][0]["status"], "stubbed");
        assert_eq!(data["state"], "completed_with_warnings");
    }

    #[tokio::test]
    async fn allow_stubs_false_fails_stubbed_hops() {
        let siblings = AgentRegistry::new(vec![mock(
            "mcp-enterprise-proc",
            &["spend_concentration"],
            MockKind::Stub,
        )]);
        let (task, data) = run(
            siblings,
            json!({
                "allow_stubs": false,
                "sequence":[{"id":"s","target_agent":"mcp-enterprise-proc","skill":"spend_concentration"}]
            }),
        )
        .await;
        assert_eq!(data["state"], "failed");
        assert_eq!(task["status"], "failed");
    }

    #[tokio::test]
    async fn foreach_circuit_breaker_skips_after_two_same_errors() {
        let siblings = AgentRegistry::new(vec![
            mock("mcp-lindle", &["list-all-suppliers"], MockKind::List),
            mock("mcp-bad", &["vendor-risk-analysis"], MockKind::Error),
        ]);
        let (_, data) = run(
            siblings,
            json!({"sequence":[
                {"id":"list","target_agent":"mcp-lindle","skill":"list-all-suppliers"},
                {"id":"risk","target_agent":"mcp-bad","skill":"vendor-risk-analysis",
                 "foreach":{"prior_hop":"list","item_field":"vendor_name","item_arg":"vendor_name","max":10}}
            ]}),
        )
        .await;
        let children = data["hops"][1]["results"].as_array().unwrap();
        let skipped = children
            .iter()
            .filter(|c| c.get("status") == Some(&json!("skipped")))
            .count();
        assert!(skipped >= 1, "expected skips, got {children:?}");
    }

    #[test]
    fn skill_meta_reexport() {
        assert!(coop_recipes::is_write_skill("rfq_create"));
    }
}
