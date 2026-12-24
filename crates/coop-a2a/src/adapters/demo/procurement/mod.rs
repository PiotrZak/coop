//! In-hub `procurement-orchestrator` — **demo-only** sequencer (not Process BC).
//! Hop tables come from shared `coop-recipes`.

use crate::agent_backend::{AgentBackend, AgentRegistry};
use crate::models::{
    message_from_params, task_with_status, Artifact, JsonRpcRequest, JsonRpcResponse, Message,
    TaskStatus,
};
use crate::observability::{observe_child, SpanAttrs};
use anyhow::{bail, Result};
use coop_recipes::{
    apply_prior_briefing, build_tool_args, classify_payload, country_for_supplier,
    covered_country_name, derive_run_state, dominant_country_from_prior, extract_data_items,
    hop_is_error, industry_fallback_query, industry_for_supplier, industry_from_prior,
    item_arg_value, mcp_tool_payload, quality_report, search_result_empty, short_supplier_query,
    summarize_hops, tenant_from_data, HopQuality, HopStatus, RecipeCatalog, RunState, SequenceHop,
    SequenceResolver, ToolSchema, FOREACH_CAP,
};
use coop_registry::AgentBackendConfig;
use serde_json::{json, Value};
use std::sync::Arc;

pub struct ProcurementOrchestrator {
    cfg: AgentBackendConfig,
    siblings: AgentRegistry,
    catalog: Arc<dyn RecipeCatalog>,
}

impl ProcurementOrchestrator {
    pub fn new(cfg: AgentBackendConfig, siblings: AgentRegistry) -> Self {
        Self::with_catalog(
            cfg,
            siblings,
            Arc::new(coop_recipes::procurement::catalog()),
        )
    }

    pub fn with_catalog(
        cfg: AgentBackendConfig,
        siblings: AgentRegistry,
        catalog: Arc<dyn RecipeCatalog>,
    ) -> Self {
        Self {
            cfg,
            siblings,
            catalog,
        }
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

    fn signal_prior(prior: &[Value]) -> Vec<Value> {
        prior
            .iter()
            .filter(|h| {
                matches!(
                    h.get("id").and_then(|v| v.as_str()),
                    Some("1.signal.risk" | "1.signal.renewals")
                )
            })
            .cloned()
            .collect()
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
        let mut items = extract_data_items(&payload);
        if hop.id == "3.market.tenders" {
            for other in prior {
                let other_id = other.get("id").and_then(|v| v.as_str());
                if other_id == Some(spec.prior_hop.as_str())
                    || other_id == Some("1.signal.suppliers")
                {
                    continue;
                }
                if HopStatus::from_value(other) != Some(HopStatus::Ok) {
                    continue;
                }
                let extra = mcp_tool_payload(other).unwrap_or(json!({}));
                items.extend(extract_data_items(&extra));
            }
            let mut seen = Vec::new();
            items.retain(|item| {
                let Some(name) = item_arg_value(item, "supplier_name")
                    .and_then(|v| v.as_str().map(str::to_string))
                else {
                    return false;
                };
                if seen.iter().any(|n| n == &name) {
                    false
                } else {
                    seen.push(name);
                    true
                }
            });
        }
        let max = spec.max.min(FOREACH_CAP);
        let mut out = Vec::new();
        for item in items.into_iter().take(max) {
            let Some(val) = item_arg_value(&item, &spec.item_field) else {
                continue;
            };
            let mut row = json!({ spec.item_arg.clone(): val });
            if let Some(obj) = row.as_object_mut() {
                let name = val.as_str().unwrap_or("");
                if let Some(country) = item
                    .get("country")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| country_for_supplier(name, prior))
                    .or_else(|| dominant_country_from_prior(&Self::signal_prior(prior)))
                    .and_then(|country| covered_country_name(&country, prior))
                {
                    obj.insert("country".into(), json!(country));
                }
                if let Some(industry) = item
                    .get("industry")
                    .or_else(|| item.get("category"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| industry_for_supplier(name, prior))
                    .or_else(|| industry_from_prior(&Self::signal_prior(prior)))
                {
                    obj.insert("industry".into(), json!(industry));
                }
            }
            out.push(row);
        }
        if out.is_empty() {
            return Err(format!(
                "foreach `{}`: no items with field `{}` from hop `{}`",
                hop.id, spec.item_field, spec.prior_hop
            ));
        }
        Ok(out)
    }

    async fn schema_for(&self, hop: &SequenceHop) -> Option<ToolSchema> {
        let agent = self.siblings.get(&hop.target_agent)?;
        agent.tool_schema(&hop.skill).await
    }

    async fn hop_is_write(&self, hop: &SequenceHop) -> bool {
        hop.write || self.schema_for(hop).await.map(|s| s.write).unwrap_or(false)
    }

    async fn hop_data(
        &self,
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

        let schema = self.schema_for(hop).await;
        let mut args = build_tool_args(schema.as_ref(), &shared, item)?;
        if hop.skill == "list-all-suppliers" {
            if let Some(obj) = args.as_object_mut() {
                obj.remove("limit");
            }
        }
        // Map Lindle rows → sink args (query/country/…) when unset.
        if let Some(schema) = schema.as_ref() {
            apply_prior_briefing(&schema.properties, &mut args, prior);
        }
        if item.is_some() {
            if let Some(obj) = args.as_object_mut() {
                let name = obj
                    .get("query")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if item.and_then(|v| v.get("country")).is_none()
                    && country_for_supplier(&name, prior).is_none()
                    && dominant_country_from_prior(&Self::signal_prior(prior)).is_none()
                {
                    obj.remove("country");
                }
            }
        }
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

    fn hop_skip(hop: &SequenceHop, id: &str, err: impl ToString) -> Value {
        json!({
            "id": id,
            "target_agent": hop.target_agent,
            "skill": hop.skill,
            "status": HopStatus::Skipped.as_str(),
            "error": err.to_string(),
        })
    }

    fn scope_search_country(
        schema: Option<&ToolSchema>,
        prior: &[Value],
        data: &mut Value,
    ) -> Result<(), String> {
        let Some(schema) = schema else {
            return Ok(());
        };
        if !(schema.accepts("query") && schema.accepts("country")) {
            return Ok(());
        }
        let Some(obj) = data.as_object_mut() else {
            return Ok(());
        };
        let country = obj
            .get("country")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        match country
            .as_deref()
            .and_then(|c| covered_country_name(c, prior))
        {
            Some(covered) => {
                obj.insert("country".into(), json!(covered));
                Ok(())
            }
            None if country.is_some() => {
                Err(format!("uncovered_country:{}", country.unwrap_or_default()))
            }
            None => Err("missing_country".into()),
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
        let attrs = SpanAttrs {
            metadata: json!({
                "backend.kind": "local_orchestrator",
                "hop.id": hop.id,
                "target_agent": hop.target_agent,
                "skill": hop.skill,
            }),
            input: Some(json!({
                "hop": hop.id,
                "target_agent": hop.target_agent,
                "skill": hop.skill,
            })),
            tags: vec!["procurement".into(), "hop".into()],
            ..Default::default()
        };
        observe_child("procurement.hop", attrs, |sink| async move {
            let mut data = match self.hop_data(payload, hop, prior, item).await {
                Ok(d) => d,
                Err(e) => {
                    sink.set_error(e.to_string());
                    return Self::hop_fail(hop, child_id, e);
                }
            };
            let schema = self.schema_for(hop).await;
            if let Err(e) = Self::scope_search_country(schema.as_ref(), prior, &mut data) {
                sink.set_error(e.to_string());
                return Self::hop_skip(hop, child_id, e);
            }
            let agent = match self.siblings.resolve(Some(&hop.target_agent), &hop.skill) {
                Ok(a) => a,
                Err(e) => {
                    sink.set_error(e.to_string());
                    return Self::hop_fail(hop, child_id, e);
                }
            };
            let child = Self::child_request(req, hop, data);
            match agent.dispatch_skill(&hop.skill, &child).await {
                Ok(resp) => {
                    let result = resp.result.clone().unwrap_or(json!(null));
                    if let Some(err) = hop_is_error(&result) {
                        sink.set_error(err.to_string());
                        let mut row = Self::hop_fail(hop, child_id, err);
                        row.as_object_mut().unwrap().insert("result".into(), result);
                        sink.set_output(row.clone());
                        row
                    } else {
                        let tool = result
                            .pointer("/artifact/data")
                            .cloned()
                            .unwrap_or(result.clone());
                        let quality = classify_payload(&hop.skill, &tool);
                        let row = json!({
                            "id": child_id,
                            "target_agent": hop.target_agent,
                            "skill": hop.skill,
                            "status": quality.to_hop_status().as_str(),
                            "result": result,
                            "quality": quality.as_str(),
                        });
                        sink.set_output(row.clone());
                        row
                    }
                }
                Err(e) => {
                    sink.set_error(e.to_string());
                    Self::hop_fail(hop, child_id, e)
                }
            }
        })
        .await
    }

    async fn dispatch_with_industry_fallback(
        &self,
        req: &JsonRpcRequest,
        payload: &Value,
        hop: &SequenceHop,
        prior: &[Value],
        item: Option<&Value>,
        child_id: &str,
    ) -> Value {
        let row = self
            .dispatch_one(req, payload, hop, prior, item, child_id)
            .await;
        if HopStatus::from_value(&row) == Some(HopStatus::Error) || !search_result_empty(&row) {
            return row;
        }
        let current_query = item
            .and_then(|v| v.get("query"))
            .and_then(|v| v.as_str())
            .or_else(|| {
                row.pointer("/result/artifact/data/_meta/provenance/replay/arguments/query")
                    .and_then(|v| v.as_str())
            })
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if current_query.is_none() {
            return row;
        }
        let mut fallback_item = item.cloned().unwrap_or_else(|| json!({}));
        if fallback_item
            .get("industry")
            .and_then(|v| v.as_str())
            .is_none_or(|s| s.is_empty())
        {
            let shared = if let Some(steps) = payload.get("steps") {
                steps
                    .get(&hop.id)
                    .or_else(|| steps.get(&hop.skill))
                    .cloned()
                    .unwrap_or_else(|| Self::shared_data(payload))
            } else {
                Self::shared_data(payload)
            };
            if let Some(industry) = shared
                .get("industry")
                .or_else(|| shared.get("category"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                if let Some(obj) = fallback_item.as_object_mut() {
                    obj.insert("industry".into(), json!(industry));
                }
            }
        }
        if let Some(short) = current_query.and_then(short_supplier_query) {
            let mut retry_item = fallback_item.clone();
            if let Some(obj) = retry_item.as_object_mut() {
                obj.insert("query".into(), json!(short.clone()));
            }
            let retry = self
                .dispatch_one(req, payload, hop, prior, Some(&retry_item), child_id)
                .await;
            if HopStatus::from_value(&retry) != Some(HopStatus::Error)
                && !search_result_empty(&retry)
            {
                return retry;
            }
            fallback_item = retry_item;
            let Some(industry) =
                industry_fallback_query(Some(&fallback_item), prior, Some(short.as_str()))
            else {
                return retry;
            };
            if let Some(obj) = fallback_item.as_object_mut() {
                obj.insert("query".into(), json!(industry));
            }
            return self
                .dispatch_one(req, payload, hop, prior, Some(&fallback_item), child_id)
                .await;
        }
        let Some(industry) = industry_fallback_query(Some(&fallback_item), prior, current_query)
        else {
            return row;
        };
        let mut retry_item = fallback_item;
        if let Some(obj) = retry_item.as_object_mut() {
            obj.insert("query".into(), json!(industry));
        }
        self.dispatch_one(req, payload, hop, prior, Some(&retry_item), child_id)
            .await
    }

    async fn run(&self, req: &JsonRpcRequest) -> Result<Value> {
        let payload = message_from_params(&req.params)
            .data_value()
            .unwrap_or_else(|| json!({}));
        let resolved = SequenceResolver::new(self.catalog.as_ref()).resolve(&payload)?;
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

            let is_write = self.hop_is_write(hop).await;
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
                                }));
                                skipped += 1;
                                continue;
                            }
                            let row = self
                                .dispatch_with_industry_fallback(
                                    req,
                                    &payload,
                                    hop,
                                    &results,
                                    Some(item),
                                    &cid,
                                )
                                .await;
                            let st = HopStatus::from_value(&row);
                            if st == Some(HopStatus::Skipped) {
                                skipped += 1;
                                consecutive_same = None;
                            } else if st == Some(HopStatus::Error) {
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
                .dispatch_with_industry_fallback(req, &payload, hop, &results, None, &hop.id)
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
            "domain": resolved.domain,
            "category": resolved.category,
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
            let attrs = SpanAttrs {
                metadata: json!({
                    "backend.kind": "local_orchestrator",
                    "agent_id": self.cfg.id,
                    "skill": skill,
                }),
                input: Some(json!({ "skill": skill })),
                tags: vec!["procurement".into(), "sequence".into()],
                ..Default::default()
            };
            observe_child("procurement.sequence", attrs, |sink| async move {
                match self.run(req).await {
                    Ok(data) => {
                        let state = data
                            .get("state")
                            .and_then(|v| v.as_str())
                            .and_then(RunState::parse)
                            .unwrap_or(RunState::Completed);
                        sink.set_output(data.clone());
                        if matches!(state, RunState::Failed | RunState::Partial) {
                            sink.set_error(format!("sequence {}", state.as_str()));
                        }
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
        RiskRenewal,
        Search(Arc<std::sync::Mutex<Vec<Value>>>),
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

    fn mock_schema(skill: &str) -> Option<ToolSchema> {
        let (properties, required, write): (&[&str], &[&str], bool) = match skill {
            "oc_coverage" => (&[], &[], false),
            "oc_tender_search" => (
                &[
                    "query",
                    "country",
                    "status",
                    "category",
                    "min_value",
                    "days",
                    "limit",
                ],
                &[],
                false,
            ),
            "list-all-suppliers" => (&["limit", "offset", "cursor"], &[], false),
            "top-risk-suppliers" | "renewal-impact-analysis" => (&["limit"], &[], false),
            "vendor-risk-analysis" => (
                &["vendor_name", "supplier_name", "supplier_id", "name"],
                &["vendor_name"],
                false,
            ),
            "rfq_create" => (
                &[
                    "title",
                    "query",
                    "items",
                    "supplier_ids",
                    "deadline",
                    "created_by",
                ],
                &[],
                true,
            ),
            // Live Exa schemas come from tools/list; mocks stand in for that shape.
            "web_search_exa" => (&["query", "numResults", "objective"], &["query"], false),
            "web_fetch_exa" => (&["urls", "maxCharacters", "offset"], &[], false),
            _ => return None,
        };
        Some(ToolSchema {
            properties: properties.iter().map(|s| (*s).to_string()).collect(),
            required: required.iter().map(|s| (*s).to_string()).collect(),
            write,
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
                            {"vendor_name":"A","country":"Italy"},
                            {"vendor_name":"B","country":"Italy"},
                            {"vendor_name":"C","country":"Italy"},
                            {"vendor_name":"D","country":"Italy"}
                        ]);
                        mcp_task(
                            skill,
                            json!({"content":[{"type":"text","text": items.to_string()}]}),
                        )
                    }
                    MockKind::RiskRenewal => {
                        let items = if skill == "top-risk-suppliers" {
                            json!([{
                                "supplier_name": "CONSCOOP",
                                "country": "Italy",
                                "industry": "Manufacturing"
                            }])
                        } else {
                            json!([
                                {"supplier_name": "CONSCOOP"},
                                {"supplier_name": "NoSuchSupplierXYZ"}
                            ])
                        };
                        mcp_task(
                            skill,
                            json!({"content":[{"type":"text","text": json!({"data": items}).to_string()}]}),
                        )
                    }
                    MockKind::Search(slot) => {
                        let data = message_from_params(&req.params)
                            .data_value()
                            .unwrap_or(json!({}));
                        if skill == "oc_coverage" {
                            mcp_task(
                                skill,
                                json!({"structuredContent":{"countries":1,"sources":[{"country":"Italy"}]}}),
                            )
                        } else {
                            slot.lock().unwrap().push(data.clone());
                            let query = data.get("query").and_then(|v| v.as_str()).unwrap_or("");
                            let hit = query == "CONSCOOP" || query == "Manufacturing";
                            let payload = if hit {
                                json!({"count":1,"processes":[{"ocid":"oc-1","award_supplier": query}]})
                            } else {
                                json!({"count":0,"processes":[]})
                            };
                            mcp_task(skill, json!({"structuredContent": payload}))
                        }
                    }
                };
                Ok(JsonRpcResponse::ok(req.id.clone(), body))
            })
        }
        fn tool_schema<'a>(
            &'a self,
            skill: &'a str,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<ToolSchema>> + Send + 'a>>
        {
            Box::pin(async move { mock_schema(skill) })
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
                "data": {"tenant_id": "acme", "days_ahead": 90, "query": "it", "country": "Italy", "limit": 5, "junk": true},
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
    async fn risk_renewal_scan_searches_tenders_per_risk_name() {
        let slot = Arc::new(std::sync::Mutex::new(None));
        let siblings = AgentRegistry::new(vec![
            mock(
                "mcp-lindle",
                &[
                    "list-all-suppliers",
                    "top-risk-suppliers",
                    "renewal-impact-analysis",
                ],
                MockKind::List,
            ),
            mock(
                "pipeworx",
                &["oc_coverage", "oc_tender_search"],
                MockKind::Capture(slot.clone()),
            ),
        ]);
        let (_, data) = run(
            siblings,
            json!({
                "on": "risk.renewal.market_scan",
                "data": {"tenant_id": "acme", "limit": 3}
            }),
        )
        .await;
        assert_eq!(data["hops"][0]["id"], "1.signal.suppliers");
        assert_eq!(data["hops"][1]["id"], "1.signal.risk");
        assert_eq!(data["hops"][2]["id"], "1.signal.renewals");
        assert_eq!(data["hops"][3]["id"], "2.market.coverage");
        assert_eq!(data["hops"][4]["id"], "3.market.tenders");
        assert_eq!(data["hops"][4]["foreach"], true);
        let captured = slot.lock().unwrap().clone().unwrap();
        assert_eq!(captured["query"], "D");
        assert_eq!(captured["country"], "Italy");
        assert_eq!(data["hops"][4]["results"].as_array().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn risk_renewal_scan_falls_back_to_industry_when_supplier_misses() {
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let siblings = AgentRegistry::new(vec![
            mock(
                "mcp-lindle",
                &[
                    "list-all-suppliers",
                    "top-risk-suppliers",
                    "renewal-impact-analysis",
                ],
                MockKind::RiskRenewal,
            ),
            mock(
                "pipeworx",
                &["oc_coverage", "oc_tender_search"],
                MockKind::Search(calls.clone()),
            ),
        ]);
        let (_, data) = run(
            siblings,
            json!({
                "on": "risk.renewal.market_scan",
                "data": {"tenant_id": "acme", "limit": 3}
            }),
        )
        .await;
        let captured = calls.lock().unwrap().clone();
        let queries: Vec<&str> = captured
            .iter()
            .filter_map(|c| c.get("query").and_then(|v| v.as_str()))
            .collect();
        assert_eq!(data["hops"][4]["items"], 2);
        assert_eq!(queries, ["CONSCOOP", "NoSuchSupplierXYZ", "Manufacturing"]);
        assert_eq!(captured[0]["country"], "Italy");
        assert_eq!(captured[2]["country"], "Italy");
        let first =
            &data["hops"][4]["results"][0]["result"]["artifact"]["data"]["structuredContent"];
        let second =
            &data["hops"][4]["results"][1]["result"]["artifact"]["data"]["structuredContent"];
        assert_eq!(first["count"], 1);
        assert_eq!(second["count"], 1);
        assert_eq!(first["processes"][0]["award_supplier"], "CONSCOOP");
        assert_eq!(second["processes"][0]["award_supplier"], "Manufacturing");
    }

    #[tokio::test]
    async fn tender_search_skips_when_country_is_missing() {
        let siblings = AgentRegistry::new(vec![mock(
            "pipeworx",
            &["oc_tender_search"],
            MockKind::Echo,
        )]);
        let (_, data) = run(
            siblings,
            json!({
                "sequence":[{"id":"t","target_agent":"pipeworx","skill":"oc_tender_search"}],
                "data":{"query":"Decathlon","limit":3}
            }),
        )
        .await;
        assert_eq!(data["hops"][0]["status"], "skipped");
        assert_eq!(data["hops"][0]["error"], "missing_country");
        assert_eq!(data["quality"]["skipped"], 1);
        assert_eq!(data["quality"]["real"], 0);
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
    fn write_hop_from_recipe() {
        let hops = coop_recipes::tenant_renewal_watch();
        assert!(hops.iter().any(|h| h.skill == "rfq_create" && h.write));
    }

    #[tokio::test]
    async fn custom_dynamic_catalog_runs_through_orchestrator() {
        let custom = coop_recipes::DynamicCatalog::from_json(&json!([{
            "event": "compliance.kyc.screen",
            "domain": "compliance",
            "category": "onboarding",
            "hops": [
                {"id": "1.screen", "target_agent": "kyc-svc", "skill": "sanctions.check"}
            ]
        }]))
        .unwrap();
        let siblings =
            AgentRegistry::new(vec![mock("kyc-svc", &["sanctions.check"], MockKind::Echo)]);
        let cfg = AgentBackendConfig {
            id: "procurement-orchestrator".into(),
            kind: coop_registry::AgentBackendKind::LocalOrchestrator,
            base_url: String::new(),
            auth_secret: String::new(),
            auth_style: coop_registry::AuthStyle::Bearer,
            health_path: String::new(),
            default_tenant_id: String::new(),
            skills: vec!["procurement.sequence".into()],
            routes: vec![],
            priority: 100,
            required: false,
        };
        let orch = ProcurementOrchestrator::with_catalog(cfg, siblings, Arc::new(custom));
        let req = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: "kyc-1".into(),
            method: "message/send".into(),
            params: json!({
                "skill": "procurement.sequence",
                "message": {"role": "user", "parts": [{"kind": "data", "data": {
                    "on": "compliance.kyc.screen",
                    "data": {"entity": "Acme"}
                }}]}
            }),
        };
        let resp = orch
            .dispatch_skill("procurement.sequence", &req)
            .await
            .unwrap();
        let data = &resp.result.unwrap()["artifact"]["data"];
        assert_eq!(data["domain"], "compliance");
        assert_eq!(data["category"], "onboarding");
        assert_eq!(data["state"], "completed");
        assert_eq!(data["hops"][0]["skill"], "sanctions.check");
    }
}
