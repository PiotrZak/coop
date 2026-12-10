# Redis Iris — Coop evaluation & usage plan

**Status:** plan / evaluate (not integrated)  
**Product:** [Redis Iris](https://redis.io/iris/) · [Docs](https://redis.io/docs/latest/develop/ai/context-engine/)  
**Related:** [STORE.md](./STORE.md) · [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) · [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) · [TODO_LANGFUSE.md](./TODO_LANGFUSE.md)

## Naming

| Term | Meaning |
|------|---------|
| **Redis** | What Coop uses today via `coop-store` (`COOP_REDIS_URL`) for auth, agents, fleets |
| **Redis Iris** | Redis’s **agent context engine** product (memory, playbooks, gateway, router, Lens, mesh) |

Coop does **not** use Redis Iris yet. Hub config stays on plain Redis. Iris is a candidate for **answers, memory, audit trails, and agent messaging** — not a rename of `coop-store`.

## What Redis Iris provides

From Redis’s Iris suite ([overview](https://redis.io/iris/), [context engine docs](https://redis.io/docs/latest/develop/ai/context-engine/)):

| Capability | What it does |
|------------|----------------|
| **[Agent Memory](https://redis.io/agent-memory/)** | Short-term + long-term memory across sessions (preferences, past decisions, continuity) |
| **[Agent Playbooks](https://redis.io/agent-playbooks/)** | Reuse approved answers/procedures for recurring intents (less recompute) |
| **[Context Gateway](https://redis.io/context-gateway/)** | One MCP endpoint over business data + other MCP tools / Redis data |
| **[Intent Router](https://redis.io/intent-router/)** | Classify message meaning → route to FAQ, skill, human, or LLM |
| **[Lens](https://redis.io/redis-lens/)** | Trace each turn: which context entered the prompt / why the agent answered that way |
| **[Agent Mesh](https://redis.io/agent-mesh/)** | Durable agent streams; resume after disconnect |

Also called out by Redis: SDKs/CLI (`redis-iris`), managed or self-managed, Data Integration for near-real-time DB → Redis sync.

## Does Coop benefit?

Coop today: **A2A auth hub** — AuthN/Z, trust, skill → adapter (`agents-http`, MCP, MAS, peers, procurement-orchestrator). It does **not** own LLM chat memory or procurement SoT (Lindle).

| Iris capability | Coop benefit? | Fit | Notes |
|-----------------|---------------|-----|--------|
| **Agent Memory** | **Yes — high** | Persist A2A/MCP/Temporal **answers** and run context across sessions; backs [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) without inventing all of `coop:result:*` | Map `task_id` / `workflow_id` / `fleet_id` / `tenant` into memory namespaces; never store outbound secrets |
| **Lens** | **Yes — high** | Audit “who called which skill → what artifact”; complements or may overlap [TODO_LANGFUSE.md](./TODO_LANGFUSE.md) | Prefer one tracing story (Lens vs Langfuse) — spike before dual-writing |
| **Agent Mesh** | **Maybe — medium** | Long Temporal/human-gate waits, peer A2A streams, reconnect after drop | Coop is mostly request/response `/a2a` today; Mesh helps if we add streaming or brittle long sessions |
| **Context Gateway** | **Maybe — medium** | Unify Lindle MCP + Exa + Redis hub facts behind one MCP for *LLM* agents | Coop already registers MCP as an equal adapter; Gateway is more for “one MCP for many sources” in front of chat agents — useful if Coop grows a conversational front door, not required for hub routing |
| **Intent Router** | **Low for core hub** | Coop routes on explicit `target_agent` + `skill` (deterministic AuthZ) | Semantic intent routing would **bypass** hub RBAC unless it only *suggests* targets that Coop still authorizes. Do not replace A2A routing with Intent Router. Optional later for a natural-language façade |
| **Agent Playbooks** | **Low–medium** | Cache stable MCP/read-only answers (e.g. repeated `list-all-suppliers` for a tenant) | Risk of stale graph data; use only for approved, TTL’d digests — not for contracts/negotiations |

### Keep on plain Redis (`coop-store`)

- Principals / API keys / encrypted outbound secrets  
- Agent registry + routes  
- Fleet membership (trust boundary)  

Iris is a poor fit as the **SoT for AuthN secrets** and fleet ACL; keep those in Coop’s existing key layout ([STORE.md](./STORE.md)).

### Hybrid (recommended direction)

```text
Coop gateway
  ├─ coop-store (Redis)     auth · agents · fleets · secrets
  ├─ /a2a message/send      AuthN → route → adapters
  └─ Redis Iris (optional)  memory of results · Lens trails · maybe Mesh
         ▲
         └── write after each successful/failed hop (no secrets)
```

## How Coop would use it (if adopted)

1. **After** `HubService` completes a dispatch → write task + artifact summary to **Agent Memory** (and/or Lens event).  
2. **Temporal** stage complete → attach `workflow_id` / stage memory; link hop `task_id`s.  
3. **Read path** — `GET /results/{id}` may fetch from Iris Memory, or Coop proxies Iris; AuthZ still Coop (fleet membership / principal).  
4. **Do not** let Intent Router choose `target_agent` without Coop AuthZ.  
5. **Do not** put `MCP_SERVER_SECRET` / API keys in Iris payloads.

## Spike checklist

- [ ] Install / connect `redis-iris` (Cloud or self-managed) against a non-prod Redis  
- [ ] Agent Memory: store one MCP `list-all-suppliers` result + retrieve by `task_id`  
- [ ] Lens: one `/a2a` turn trail vs Langfuse TODO — pick primary auditor  
- [ ] Agent Mesh: only if we have a streaming or multi-minute open session pain  
- [ ] Context Gateway: only if we want a single MCP façade in front of Lindle MCP + others  
- [ ] Intent Router / Playbooks: explicit “no” for hub AuthZ path unless behind a NL gateway  
- [ ] Decision recorded in [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) (Option A keys vs B Iris vs hybrid)  
- [ ] Update [STORE.md](./STORE.md) + ops (env vars, cost, data residency)

## Non-goals

- Replacing Lindle Neo4j / contract SoT with Iris  
- Replacing Coop A2A AuthN/Z or Agent Card with Intent Router  
- Renaming `coop-store` to “Iris” (avoids confusion with this product)

## References

- [Redis Iris](https://redis.io/iris/)  
- [Redis Iris docs (context engine)](https://redis.io/docs/latest/develop/ai/context-engine/)  
- [Agent Memory](https://redis.io/agent-memory/) · [Playbooks](https://redis.io/agent-playbooks/) · [Context Gateway](https://redis.io/context-gateway/) · [Intent Router](https://redis.io/intent-router/) · [Lens](https://redis.io/redis-lens/) · [Agent Mesh](https://redis.io/agent-mesh/)
