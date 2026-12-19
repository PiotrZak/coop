# TODO — Platform (store · MCP adapters · observability)

**Status:** result store Option A (writes + read HTTP) on current `schema=2` store; Exa / SO / Langfuse still open  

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

- [ ] `AuthStyle::ApiKeyHeader` + `exa` backend from env — [PLAN_EXA.md](./PLAN_EXA.md)
- [ ] Skills + Agent Card; demo fleet when env set; smoke test
- [ ] Optional Discover hop / RBAC

### Stack Overflow MCP

- [ ] Spike OAuth + tools/call; choose proxy vs native OAuth — [TODO_STACKOVERFLOW_MCP.md](./TODO_STACKOVERFLOW_MCP.md)
- [ ] Connect recipe; optional fleet AuthZ; attribution / rate limits documented

### Langfuse

- [ ] Spans for `a2a.message_send` (trust band, skill, backend, tenant) — [TODO_LANGFUSE.md](./TODO_LANGFUSE.md)
- [ ] Align with Lindle/YCA patterns; no secrets in attributes

## Non-goals (v0)

- No Exa/SO SDK crates; no bypassing Coop AuthN
- No replacing Lindle deal SoT or graph tools
