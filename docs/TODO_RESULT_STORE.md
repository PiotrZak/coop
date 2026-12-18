# TODO — Persist answers & artifacts in Redis

**Status:** Option A implemented in `coop-store` (`results` / `runs`) — hub + gateway write hooks; read HTTP still later. **Track remainder in** [TODO_PLATFORM.md](./TODO_PLATFORM.md)  
**Related:** [REDIS_IRIS.md](./REDIS_IRIS.md) · [STORE.md](./STORE.md) · [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md)

Today Redis holds **hub config** only (auth, agents, fleets). A2A/`message/send` results (MCP tools, AgentsHttp, MAS, peers, in-hub sequencer) and Temporal pipeline artifacts are **response-only** — lost after the HTTP/workflow reply.

> **Naming:** Coop docs historically nicknamed the Redis hub store “Iris.” That is **not** [Redis Iris](https://redis.io/iris/) (Redis’s agent context/memory product). Below, “Redis” = our `coop-store` keys; “Redis Iris” = the external product we may reuse.

## Goal

Save every answered hop and Temporal artifact so clients can fetch by id, audit a run, and resume without re-calling upstreams.

## Option A — Coop Redis keys (`coop-store`) — **adopted in** [PLAN_REDIS.md](./PLAN_REDIS.md)

Custom hashes/indexes under the hub Redis redesign:

```text
coop:result:{task_id}                         HASH   skill, target_agent, agent_id, tenant_id,
                                                      status, created_at, artifact (JSON), proof/trust
coop:result:index:by_agent:{agent_id}         ZSET   score=ts → task_id
coop:result:index:by_fleet:{fleet_id}         ZSET   score=ts → task_id   (optional)

coop:run:{workflow_id}                        HASH   fleet_id, contract/run_key, status, updated_at
coop:run:{workflow_id}:artifacts              LIST/HASH   stage → artifact JSON (or task_id refs)
coop:run:index:by_fleet:{fleet_id}            ZSET   score=ts → workflow_id
```

Prefer **refs**: Temporal stages point at `coop:result:{task_id}` when the hop went through Coop `/a2a`.

## Option B — Reuse [Redis Iris](https://redis.io/iris/) (evaluate)

Full capability ↔ Coop fit matrix: **[REDIS_IRIS.md](./REDIS_IRIS.md)**.

Short version: **Agent Memory** + **Lens** are the strongest fits for persisted answers/audit; **Mesh** maybe; **Context Gateway** only for an MCP façade; **Intent Router / Playbooks** must not bypass Coop AuthZ.

**Decision gate:** spike per [REDIS_IRIS.md](./REDIS_IRIS.md); keep auth/agents/fleets on plain Redis.

- [ ] Spike Redis Iris vs custom `coop:result:*` (fit, cost, ops, AuthZ)
- [ ] If reused: document mapping task_id / workflow_id → Iris memory keys; no secrets in Iris payloads
- [ ] If not reused: implement Option A below

## What to store (either option)

| Source | When | Payload |
|--------|------|---------|
| `POST /a2a` `message/send` | After successful (and failed) hub dispatch | Task id, skill, `target_agent`, principal, trust band, status, artifact JSON (incl. MCP `tools/call` result) |
| In-hub `procurement.sequence` | Per hop + final aggregate | Same as above; hop ids from sequencer |
| Temporal `ContractPipeline` | After each activity / gate / workflow result | Workflow id, run key, stage, hop artifacts, draft package / gate decision summary |

**Do not store:** outbound secrets, raw Bearer tokens, MCP shared secret.

## Write paths (Option A)

1. **Gateway hub** — after `HubService` gets `JsonRpcResponse` / task, `ResultStore::put` (best-effort if Redis down unless `COOP_REQUIRE_REDIS=1`).
2. **Temporal worker** — after activity that calls Coop, or on workflow completion, upsert `coop:run:*` + link hop result ids.
3. **Read API (later)** — `GET /results/{task_id}`, `GET /runs/{workflow_id}` (AuthZ: caller principal / fleet membership).

## Non-goals (v0)

- Replacing Lindle Neo4j / contract SoT
- Full conversation transcript UI
- Infinite retention (add TTL / max index size when implementing)
- Replacing hub config store (auth/agents/fleets) with Iris on day one

## Checklist

- [x] Decide Option A vs B (or hybrid: config in Redis, results/memory in Redis Iris) — **Option A**
- [x] `coop-store` layer `results` / `runs`
- [x] Persist every `/a2a` `message/send` task + artifact (hub `ResultStore::put`)
- [x] Persist Temporal run start on gateway `POST /fleets/{id}/runs` (`RunStore`); hop artifacts via `/a2a` results
- [x] Optional TTL env (`COOP_RESULT_TTL_SECS`)
- [ ] Read endpoints + AuthZ (`GET /results*`, `GET /runs*`)
- [x] Update [STORE.md](./STORE.md) when shipped
