# Plan — Exa.ai as a Coop system backend

**TODO (checklist):** [TODO_PLATFORM.md](./TODO_PLATFORM.md) · **Index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md)

**Status:** not implemented — implementation plan  
**Spine:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [ENV.md](./ENV.md) · [FLEET.md](./FLEET.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)  
**External:** [Exa MCP](https://exa.ai/docs/get-started/exa-mcp) · [Search API](https://exa.ai/docs/search/quickstart) · `https://mcp.exa.ai/mcp`  
**Related OAuth MCP:** [TODO_STACKOVERFLOW_MCP.md](./TODO_STACKOVERFLOW_MCP.md) (Stack Overflow — different auth model)

## Verdict

Exa fits Coop as another **registered system adapter** — same pattern as Lindle (`agents-http`), MAS (`mas`), and MCP. Coop stays AuthN/Z + route; Exa owns web search / fetch / research. Deal truth stays in Lindle.

```text
speakers (agent-a / agent-b / Temporal)
        │  POST /a2a  (skill + target_agent)
        ▼
   coop-gateway  ── AuthN · Trust · RBAC
        │
        ├── agents-http  → Lindle
        ├── mas          → MAS
        ├── mcp / exa    → Exa MCP (or REST)   ◄── this plan
        └── procurement-orchestrator → sibling hops
```

## How it matches Coop layers

| Coop layer | Exa mapping |
|------------|-------------|
| **Identity** | Callers still use Coop principals (demo keys / OIDC / mTLS). Exa API key is **adapter secret**, not a speaker. |
| **Fleet** | Exa is `role: system` (invoked), never `agent` (speaker). |
| **Hub** | `message/send` → skill → `target_agent=exa` (or `mcp`) → adapter. |
| **Adapter** | Prefer existing `AgentBackendKind::Mcp` → hosted MCP. Fallback: new `ExaHttp` like `MasHttp`. |
| **Upstream** | `https://mcp.exa.ai/mcp` or `https://api.exa.ai`. |
| **Deal data** | None in Coop — search payloads are opaque; persist only if Lindle chooses. |

### What Coop is / is not (unchanged)

| Coop **does** | Coop **does not** |
|---------------|-------------------|
| Broker A2A calls to Exa tools | Store Exa results / indexes |
| Enforce RBAC on search skills | Own vendor-intel domain models |
| Advertise Exa skills on Agent Card | Run Exa OAuth browser flows in-gateway |
| Optional Discover hop via sequencer | Put Exa on contract.pipeline by default |

## Preferred design — option A (MCP)

Reuse [`McpClient`](../crates/coop-a2a/src/connectors/mcp/mod.rs): skill name = MCP tool name; body = message `data` → `tools/call`.

| Exa MCP tool | Coop skill | v0? |
|--------------|------------|-----|
| `web_search_exa` | `web_search_exa` | yes |
| `web_fetch_exa` | `web_fetch_exa` | yes |
| `web_search_advanced_exa` | `web_search_advanced_exa` | optional (`?tools=`) |
| `agent_run` / `agent_run_status` | same | later (billable; needs key) |

```bash
curl -s -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer agent-a-demo-key' \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"1","method":"message/send","params":{
    "skill":"web_search_exa",
    "target_agent":"exa",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "query":"EU battery policy latest filings"
    }}]}
  }}'
```

### Fallback — option B (`ExaHttp`)

Only if MCP auth / SSE / initialize is awkward: `AgentBackendKind` + skill→`POST /search` routes (same shape as `MasHttp`). Official auth: `Authorization: Bearer $EXA_API_KEY` or `x-api-key`.

### Non-default — option C

Lindle/MAS call Exa internally; Coop never registers Exa. Use when hub attribution on research hops is not required.

## Gaps to close (code)

Today MCP wiring (`lindle_mcp_from_env`, `HttpBackendBase::authed`):

| Gap | Today | Change |
|-----|-------|--------|
| Auth | `Bearer` + `X-MCP-Secret` (`AuthStyle::McpSecret`) | Add `AuthStyle::ApiKeyHeader` → `x-api-key` (Exa). Do not send Lindle MCP secret headers to Exa. |
| Env | Single `COOP_MCP_URL` + `MCP_SERVER_SECRET` | Prefer dedicated `EXA_MCP_URL` + `EXA_API_KEY` (id `exa`) so Lindle MCP can keep the existing slot. |
| Skills | MCP config lists `task.read` | For Exa backend: `web_search_exa`, `web_fetch_exa`, … |
| Fleet | demo systems: orchestrator · agents-http · mas | Add `{"id":"exa","role":"system",…}` |
| Health | GET `{base}{health_path}` | Confirm against Exa MCP; rely on `initialize` in `ensure_ready` if GET is wrong. |
| RBAC | skill → scope map | Map `web_*_exa` → `*.read` / `tool:invoke` (read-ish), not `task:execute` Act. |

## Procurement placement

| Journey | Exa? |
|---------|------|
| **Capability journey — Discover** | Optional hop for live web context (vendor sites, public policy, filings). |
| Analyze / Decide / Negotiate / Act / Audit | No — Lindle + MAS. |
| **Contract pipeline** | No by default. |

```text
capability.journey
  Discover ──optional──► target_agent=exa · web_search_exa / web_fetch_exa
       └──► Analyze → Decide → … (unchanged)
```

Wire into [`journey.rs`](../crates/coop-application/src/journey.rs) only after product yes — not required for adapter v0.

## Implementation checklist

### 0 — Adapter works in isolation

| # | Task | Touch |
|---|------|-------|
| 0.1 | Lock option **A** (MCP) unless spike fails | this doc |
| 0.2 | `AuthStyle::ApiKeyHeader` (+ apply in `http_base.rs`) | `coop-application`, `coop-a2a` |
| 0.3 | `exa_from_env()` → `AgentBackendConfig { id: "exa", kind: Mcp, … }` | `backends/` + orchestrator load |
| 0.4 | Document `EXA_MCP_URL` / `EXA_API_KEY` | [ENV.md](./ENV.md) |
| 0.5 | Skills on config + Agent Card | backend config / card builder |
| 0.6 | Demo fleet includes `exa` system when env set | fleet default / [FLEET.md](./FLEET.md) |
| 0.7 | Smoke curl + test (mock MCP or recorded) | `coop-tests` / script |

### 1 — Hub product polish

| # | Task |
|---|------|
| 1.1 | Optional Discover hop in `journey.rs` |
| 1.2 | RBAC skill→scope for Exa tools |
| 1.3 | Langfuse attributes (`backend.kind`, skill, latency) — see [TODO_LANGFUSE.md](./TODO_LANGFUSE.md) |
| 1.4 | Decide whether `agent_run` is in scope (billing / async poll) |

## Non-goals (v0)

- No Exa SDK crate dependency
- No OAuth-in-browser inside `coop-gateway` (server uses API key)
- No Exa persistence in Coop
- No replacing Lindle `investigate` / `correlate` with Exa

## Decision log

| Question | Choice |
|----------|--------|
| A MCP / B REST / C leave in Lindle? | **A** (default) |
| Backend id `exa` vs reuse `mcp`? | **`exa`** (dedicated env) |
| `agent_run` in v0? | **no** |
| Discover hop in v0? | **no** (adapter first) |
