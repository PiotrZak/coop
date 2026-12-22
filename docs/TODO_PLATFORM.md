# TODO — Platform (store · MCP adapters · observability)

**Status:** result store Option A (writes + read HTTP) on current `schema=2` store; Exa MCP connect-first v0 done; SO / Langfuse still open  

**Workstream index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md)  
**Deep links:** [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) · [PLAN_EXA.md](./PLAN_EXA.md) · [TODO_STACKOVERFLOW_MCP.md](./TODO_STACKOVERFLOW_MCP.md) · [REDIS_IRIS.md](./REDIS_IRIS.md) · [STORE.md](./STORE.md)

One checklist for result persistence, MCP system backends (Exa / Stack Overflow), and Langfuse. Detail docs stay as design notes; **track work here**.

## Diagram

```mermaid
flowchart TB
  C[Caller / Temporal] --> GW[coop-gateway /a2a]
  GW --> Exa[Exa.ai MCP]
  GW --> SO[Stack Overflow MCP]
  GW --> Store[(Result store coop:result:*)]
  GW --> LF[Langfuse spans]
```

## Checklist

### Result store

- [x] Decide Option A (`coop:result:*`) vs B (Redis Iris) vs hybrid — **Option A** (Iris deferred) — [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md)
- [x] Persist every `/a2a` `message/send` task + artifact
- [x] Persist Temporal hop/stage artifacts (run start on gateway; hop results via `/a2a`)
- [x] Read endpoints + AuthZ; optional TTL; update [STORE.md](./STORE.md)

### Exa MCP

- [x] Connect-first `id=exa` via `POST /agents/connect` (`kind=mcp`, `auth_style=bearer`, keyless or `EXA_API_KEY`) — [PLAN_EXA.md](./PLAN_EXA.md)
- [x] Skills `web_search_exa` / `web_fetch_exa` on connect; Agent Card MCP ads; `fleet_id=procurement`; mock smoke
- [x] RBAC: Exa search/fetch → `tool:invoke`
- [x] `capability.journey` `1.discover` → `exa` / `web_search_exa` (replaces unrouted `mas` `clutch.read`); sequencer allowlist + required `query`; dry-run reports `planned_unsupported_skill`
- [ ] Per-supplier Discover fan-out (`foreach`) — deferred: sends vendor names to a third party (needs a data-egress decision)

### Stack Overflow MCP

- [ ] Spike OAuth + tools/call; choose proxy vs native OAuth — [TODO_STACKOVERFLOW_MCP.md](./TODO_STACKOVERFLOW_MCP.md)
- [ ] Connect recipe; optional fleet AuthZ; attribution / rate limits documented

### Langfuse

- [ ] Spans for `a2a.message_send` (trust band, skill, backend, tenant) — [TODO_LANGFUSE.md](./TODO_LANGFUSE.md)
- [ ] Align with Lindle/YCA patterns; no secrets in attributes

## Non-goals (v0)

- No Exa/SO SDK crates; no bypassing Coop AuthN
- No replacing Lindle deal SoT or graph tools
