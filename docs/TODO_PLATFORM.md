# TODO — Platform (store · MCP adapters · observability)

**Status:** not implemented  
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

- [ ] Decide Option A (`coop:result:*`) vs B (Redis Iris) vs hybrid — [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md)
- [ ] Persist every `/a2a` `message/send` task + artifact
- [ ] Persist Temporal hop/stage artifacts (link to result ids when via Coop)
- [ ] Read endpoints + AuthZ; optional TTL; update [STORE.md](./STORE.md)

### Exa MCP

- [ ] `AuthStyle::ApiKeyHeader` + `exa` backend from env — [PLAN_EXA.md](./PLAN_EXA.md)
- [ ] Skills + Agent Card; demo fleet when env set; smoke test
- [ ] Optional Discover hop / RBAC

### Stack Overflow MCP

- [ ] Spike OAuth + tools/call; choose proxy vs native OAuth — [TODO_STACKOVERFLOW_MCP.md](./TODO_STACKOVERFLOW_MCP.md)
- [ ] Connect recipe; optional fleet AuthZ; attribution / rate limits documented

### Langfuse

- [x] Spans for `a2a.message_send` (trust band, skill, backend, tenant) — [TODO_LANGFUSE.md](./TODO_LANGFUSE.md)
- [x] MCP `tools/call` + procurement hop / adapter dispatch spans
- [ ] Align dashboards with Lindle/YCA when shared project is ready

## Non-goals (v0)

- No Exa/SO SDK crates; no bypassing Coop AuthN
- No replacing Lindle deal SoT or graph tools
