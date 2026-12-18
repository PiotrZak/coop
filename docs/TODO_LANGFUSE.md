# TODO — Langfuse observability

**Track checklist in:** [TODO_PLATFORM.md](./TODO_PLATFORM.md) (workstream #6)

## Why

Trace A2A calls through Coop:

`AuthN → TrustScore → skill → AgentBackend` (+ MCP `tools/call` + procurement hops)

## Implemented (v0)

OTLP/HTTP JSON → `{LANGFUSE_BASE_URL}/api/public/otel/v1/traces` (Langfuse v4).  
Legacy `/api/public/ingestion` is shut down for traces (2026-11-16).

| Span | Where |
|------|--------|
| `a2a.message_send` | hub `/a2a` root |
| `mcp.tools_call` | MCP adapter |
| `agents_http.dispatch` / `mas.dispatch` / `peer.dispatch` | adapters |
| `procurement.sequence` · `procurement.hop` | demo orchestrator |

Root metadata: `trust.band`, `skill`, `backend.kind`, `agent_id`, `tenant_id`.

| Variable | Purpose |
|----------|---------|
| `LANGFUSE_SECRET_KEY` | Bearer `sk-lf-…` (**required** to enable) |
| `LANGFUSE_PROJECT_ID` | `langfuse-project-id` header (cuid) |
| `LANGFUSE_PUBLIC_KEY` | alias for project id (compat) |
| `LANGFUSE_BASE_URL` | default `https://cloud.langfuse.com` |

Also sends `x-langfuse-ingestion-version: 4` for real-time UI.  
Span **input/output** carry the full (secret-redacted) request/response JSON — A2A result, MCP `tools/call` result, hop rows, sequence artifact. Arrays capped at 500 items; strings at 100k chars. Export is fire-and-forget.

## Checklist

- [x] Spans for `a2a.message_send` (trust band, skill, backend, tenant)
- [x] MCP `tools/call` + procurement hop spans
- [x] OTEL export (v4) — not legacy ingestion
- [x] Env docs — [ENV.md](./ENV.md) · `.env.example`
- [x] No secrets in attributes
- [ ] Align dashboards with Lindle/YCA when shared project is ready

## Non-goals (v0)

- No OpenTelemetry SDK crate (hand-rolled OTLP/JSON only)
- No LLM generation spans inside Coop (Coop does not own model calls)
- No required Langfuse for gateway boot
