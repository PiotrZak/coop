//! Langfuse observability via OTLP/HTTP JSON (Langfuse v4).
//!
//! Env (optional — off when secret missing):
//! - `LANGFUSE_SECRET_KEY` — `sk-lf-…` (Bearer)
//! - `LANGFUSE_PROJECT_ID` or `LANGFUSE_PUBLIC_KEY` — project id header
//! - `LANGFUSE_BASE_URL` — default `https://cloud.langfuse.com`
//!
//! Endpoint: `{BASE}/api/public/otel/v1/traces`
//! Headers: `Authorization: Bearer …`, `langfuse-project-id`, `x-langfuse-ingestion-version: 4`
//!
//! No secrets in attributes. Soft-fail on network errors.

use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

tokio::task_local! {
    static SPAN_CTX: SpanCtx;
}

#[derive(Clone)]
struct SpanCtx {
    /// 32-char hex
    trace_id: String,
    /// 16-char hex
    span_id: String,
}

#[derive(Clone, Default)]
pub struct SpanAttrs {
    pub metadata: Value,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub level: Option<&'static str>,
    pub status_message: Option<String>,
    pub tags: Vec<String>,
    pub user_id: Option<String>,
    pub session_id: Option<String>,
}

/// Mutable handle so callers can attach output / errors after the work finishes.
#[derive(Clone)]
pub struct SpanSink(Arc<Mutex<SpanAttrs>>);

impl SpanSink {
    pub fn set_output(&self, output: Value) {
        if let Ok(mut g) = self.0.lock() {
            g.output = Some(output);
        }
    }

    pub fn set_error(&self, message: impl Into<String>) {
        if let Ok(mut g) = self.0.lock() {
            g.level = Some("ERROR");
            g.status_message = Some(message.into());
        }
    }

    pub fn merge_metadata(&self, extra: Value) {
        if let Ok(mut g) = self.0.lock() {
            if let (Some(dst), Some(src)) = (g.metadata.as_object_mut(), extra.as_object()) {
                for (k, v) in src {
                    dst.insert(k.clone(), v.clone());
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct Langfuse {
    http: reqwest::Client,
    secret_key: String,
    project_id: String,
    base_url: String,
}

static CLIENT: OnceLock<Option<Arc<Langfuse>>> = OnceLock::new();

impl Langfuse {
    pub fn global() -> Option<Arc<Self>> {
        CLIENT
            .get_or_init(|| Self::from_env().map(Arc::new))
            .clone()
    }

    fn from_env() -> Option<Self> {
        let secret_key = std::env::var("LANGFUSE_SECRET_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;
        let project_id = std::env::var("LANGFUSE_PROJECT_ID")
            .ok()
            .or_else(|| std::env::var("LANGFUSE_PUBLIC_KEY").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;
        let base_url = std::env::var("LANGFUSE_BASE_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "https://cloud.langfuse.com".into());
        tracing::info!(%base_url, "Langfuse OTEL observability enabled");
        Some(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .ok()?,
            secret_key,
            project_id,
            base_url,
        })
    }

    fn export_fire_and_forget(&self, spans: Vec<Value>) {
        if spans.is_empty() {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(e) = this.export(spans).await {
                tracing::debug!(error = %e, "langfuse otel export skipped");
            }
        });
    }

    async fn export(&self, spans: Vec<Value>) -> anyhow::Result<()> {
        let url = format!("{}/api/public/otel/v1/traces", self.base_url);
        let body = json!({
            "resourceSpans": [{
                "resource": {
                    "attributes": [
                        otel_str("service.name", "coop-gateway"),
                        otel_str("telemetry.sdk.language", "rust"),
                        otel_str("telemetry.sdk.name", "coop"),
                    ]
                },
                "scopeSpans": [{
                    "scope": { "name": "coop", "version": env!("CARGO_PKG_VERSION") },
                    "spans": spans
                }]
            }]
        });
        let resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.secret_key))
            .header("langfuse-project-id", &self.project_id)
            .header("x-langfuse-ingestion-version", "4")
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            anyhow::bail!("langfuse otel {status}: {text}");
        }
        Ok(())
    }
}

fn otel_str(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}

fn otel_json(key: &str, value: &Value) -> Value {
    json!({ "key": key, "value": { "stringValue": value.to_string() } })
}

fn now_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

fn new_trace_id() -> String {
    Uuid::new_v4().simple().to_string()
}

fn new_span_id() -> String {
    format!("{:016x}", Uuid::new_v4().as_u128() as u64)
}

/// Keep nearly-full tool/hop payloads; only strip secrets and extreme size.
const MAX_ARRAY: usize = 500;
const MAX_STRING: usize = 100_000;

fn redact_value(v: &Value) -> Value {
    const DENY: &[&str] = &[
        "authorization",
        "auth_secret",
        "api_key",
        "apikey",
        "password",
        "secret",
        "token",
        "bearer",
    ];
    match v {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, val) in map {
                if DENY.iter().any(|d| k.eq_ignore_ascii_case(d)) {
                    out.insert(k.clone(), Value::String("[redacted]".into()));
                } else {
                    out.insert(k.clone(), redact_value(val));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => {
            let mut items: Vec<Value> = arr.iter().take(MAX_ARRAY).map(redact_value).collect();
            if arr.len() > MAX_ARRAY {
                items.push(json!({ "_truncated": arr.len() - MAX_ARRAY }));
            }
            Value::Array(items)
        }
        Value::String(s) if s.len() > MAX_STRING => Value::String(format!(
            "{}…[+{} chars]",
            &s[..MAX_STRING],
            s.len() - MAX_STRING
        )),
        other => other.clone(),
    }
}

fn take_attrs(sink: &SpanSink) -> SpanAttrs {
    sink.0.lock().map(|g| g.clone()).unwrap_or_default()
}

fn build_span(
    name: &str,
    trace_id: &str,
    span_id: &str,
    parent_span_id: Option<&str>,
    start_ns: u64,
    end_ns: u64,
    attrs: &SpanAttrs,
) -> Value {
    let mut attributes = Vec::new();
    attributes.push(otel_str("langfuse.observation.type", "span"));
    attributes.push(otel_str("langfuse.trace.name", name));
    if let Some(uid) = &attrs.user_id {
        attributes.push(otel_str("langfuse.user.id", uid));
        attributes.push(otel_str("user.id", uid));
    }
    if let Some(sid) = &attrs.session_id {
        attributes.push(otel_str("langfuse.session.id", sid));
        attributes.push(otel_str("session.id", sid));
    }
    for tag in &attrs.tags {
        attributes.push(otel_str("langfuse.trace.tags", tag));
    }
    if let Some(obj) = attrs.metadata.as_object() {
        for (k, v) in obj {
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            attributes.push(otel_str(&format!("langfuse.trace.metadata.{k}"), &s));
            attributes.push(otel_str(k, &s));
        }
    }
    if let Some(input) = attrs.input.as_ref().map(redact_value) {
        attributes.push(otel_json("langfuse.observation.input", &input));
        attributes.push(otel_json("input", &input));
    }
    if let Some(output) = attrs.output.as_ref().map(redact_value) {
        attributes.push(otel_json("langfuse.observation.output", &output));
        attributes.push(otel_json("output", &output));
    }
    if let Some(msg) = &attrs.status_message {
        attributes.push(otel_str("langfuse.observation.status_message", msg));
    }

    let error = attrs.level == Some("ERROR");
    let mut span = json!({
        "traceId": trace_id,
        "spanId": span_id,
        "name": name,
        "kind": 1,
        "startTimeUnixNano": start_ns.to_string(),
        "endTimeUnixNano": end_ns.to_string(),
        "attributes": attributes,
        "status": {
            "code": if error { 2 } else { 1 },
            "message": attrs.status_message,
        }
    });
    if let Some(parent) = parent_span_id {
        span.as_object_mut()
            .unwrap()
            .insert("parentSpanId".into(), json!(parent));
    }
    if let Some(st) = span.get_mut("status").and_then(|s| s.as_object_mut()) {
        if st.get("message").map(|m| m.is_null()).unwrap_or(true) {
            st.remove("message");
        }
    }
    span
}

/// Run `f` as the root trace + span (e.g. `a2a.message_send`).
pub async fn observe_root<F, Fut, T>(name: &str, attrs: SpanAttrs, f: F) -> T
where
    F: FnOnce(SpanSink) -> Fut,
    Fut: std::future::Future<Output = T>,
{
    observe_root_if(name, attrs, f, |_| true).await
}

/// Run `f` as a root trace, exporting it only when `should_export` accepts its result.
pub async fn observe_root_if<F, Fut, T, P>(
    name: &str,
    attrs: SpanAttrs,
    f: F,
    should_export: P,
) -> T
where
    F: FnOnce(SpanSink) -> Fut,
    Fut: std::future::Future<Output = T>,
    P: FnOnce(&T) -> bool,
{
    let Some(client) = Langfuse::global() else {
        return f(SpanSink(Arc::new(Mutex::new(attrs)))).await;
    };
    let trace_id = new_trace_id();
    let span_id = new_span_id();
    let start_ns = now_nanos();
    let sink = SpanSink(Arc::new(Mutex::new(attrs)));
    let ctx = SpanCtx {
        trace_id: trace_id.clone(),
        span_id: span_id.clone(),
    };
    let result = SPAN_CTX.scope(ctx, f(sink.clone())).await;
    let end_ns = now_nanos();
    if should_export(&result) {
        let attrs = take_attrs(&sink);
        let span = build_span(name, &trace_id, &span_id, None, start_ns, end_ns, &attrs);
        client.export_fire_and_forget(vec![span]);
    }
    result
}

/// Nested span under the current root (no-op when Langfuse off or no parent).
pub async fn observe_child<F, Fut, T>(name: &str, attrs: SpanAttrs, f: F) -> T
where
    F: FnOnce(SpanSink) -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let Some(client) = Langfuse::global() else {
        return f(SpanSink(Arc::new(Mutex::new(attrs)))).await;
    };
    let Ok(parent) = SPAN_CTX.try_with(|c| c.clone()) else {
        return f(SpanSink(Arc::new(Mutex::new(attrs)))).await;
    };
    let span_id = new_span_id();
    let start_ns = now_nanos();
    let sink = SpanSink(Arc::new(Mutex::new(attrs)));
    let child = SpanCtx {
        trace_id: parent.trace_id.clone(),
        span_id: span_id.clone(),
    };
    let result = SPAN_CTX.scope(child, f(sink.clone())).await;
    let end_ns = now_nanos();
    let attrs = take_attrs(&sink);
    let span = build_span(
        name,
        &parent.trace_id,
        &span_id,
        Some(&parent.span_id),
        start_ns,
        end_ns,
        &attrs,
    );
    client.export_fire_and_forget(vec![span]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets() {
        let v = json!({"skill":"x","auth_secret":"boom","nested":{"api_key":"k"}});
        let r = redact_value(&v);
        assert_eq!(r["auth_secret"], "[redacted]");
        assert_eq!(r["nested"]["api_key"], "[redacted]");
        assert_eq!(r["skill"], "x");
    }

    #[test]
    fn ids_are_hex_widths() {
        assert_eq!(new_trace_id().len(), 32);
        assert_eq!(new_span_id().len(), 16);
    }

    #[test]
    fn build_span_shape() {
        let attrs = SpanAttrs {
            metadata: json!({"skill": "probe"}),
            tags: vec!["coop".into()],
            user_id: Some("agent-1".into()),
            ..Default::default()
        };
        let s = build_span(
            "a2a.message_send",
            &new_trace_id(),
            &new_span_id(),
            None,
            1,
            2,
            &attrs,
        );
        assert_eq!(s["name"], "a2a.message_send");
        assert!(s["attributes"].as_array().unwrap().len() >= 3);
    }
}
