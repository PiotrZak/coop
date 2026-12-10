# TODO — Langfuse observability (not implemented)

**Track checklist in:** [TODO_PLATFORM.md](./TODO_PLATFORM.md) (workstream #6)

Intent only. No SDK, env vars, or spans in Coop yet.

## Why

Trace A2A calls through Coop:

`AuthN → TrustScore → skill → AgentBackend`

## Instrument later

| Span / attribute | Notes |
|------------------|--------|
| `a2a.message_send` | gateway `/a2a` |
| `trust.band` | `low` / `medium` / `high` |
| `skill` | e.g. `task.execute`, `task.read` |
| `backend.kind` | `agents_http` or `mcp` |
| `agent_id` / `tenant_id` | from `Principal` — no secrets |
| upstream latency / HTTP errors | MCP `tools/call` or `/agents/*` |

## Non-goals (v0)

- No Langfuse dependency in `Cargo.toml`
- No `LANGFUSE_*` env on coop-gateway
- Align with Lindle/YCA Langfuse patterns when implementing
