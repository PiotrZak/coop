# TODO — Architecture reconciliation (fundamentals hub)

**Status:** plan documented; not fully implemented  
**Spine:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [FLEET.md](./FLEET.md) · [README.md](../README.md) (Architecture reconciliation)  
**Related:** [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [STORE.md](./STORE.md) (on `feat/redis-cloud-store`) · [PLAN_EXA.md](./PLAN_EXA.md)

## Goal

Reconcile Coop to fundamentals: **observe current → diff vs desired → act**.

1. Know who is calling (AuthN + trust + RBAC)
2. Know who is connected / invocable (Iris `coop:agent:*` + fleet systems only — no speaker role)
3. Route one skill securely
4. Temporal owns durable waits; Lindle owns deal truth

## BEFORE → AFTER

| Dimension | BEFORE | AFTER |
|-----------|--------|--------|
| Speakers vs backends | `FleetRole::Agent` speakers + `system` backends | All fleet members are **system** backends from Iris; principals AuthN call/signal |
| Gates | `allows_speaker` (`role: agent`) | Authenticated `agent_id` on fleet roster |
| Orchestration | Sequencer **and** Temporal | Temporal only in prod; sequencer = demo/dry_run |
| Registry | Env + memory (± Iris) | Iris required in prod (`feat/redis-cloud-store` merge) |
| Temporal ops | Local Postgres + server | Temporal Cloud in prod |
| Gateway | Auth + route + demo orchestration | Auth + route + registry only |

## Fleet composition (do this)

One fleet per **company / pilot**, not per backend. **All roster members are `system` backends** (Iris `coop:agent:*`); no separate `role: agent` speakers. Principals AuthN call/signal; gate allow = authenticated `agent_id` on the fleet roster.

```text
Fleet "procurement"   ← all role: system (from Iris)
  agent-a / agent-b          (connected peers when URL/secret in Redis / COOP_PEERS_JSON)
  agents-http                (Lindle — primary)
  mas                        (optional support)
  mcp                        (optional tools / Exa)
  procurement-orchestrator
```

- Do **not** wire MCP into Lindle agents — register MCP on Coop, list as `system`.
- Mixing MAS into a Lindle fleet = add `mas` on the **same** roster.
- Split fleets only for different companies / trust boundaries.

## Checklist

### Speakers → Redis system backends (plan)

**Overview:** Merge Iris (`feat/redis-cloud-store`) and collapse Fleet `role: agent` speakers into Redis-connected `system` backends. Temporal gates use fleet membership (authenticated principal on roster), not a speaker role.

```text
Principal AuthN ──► coop-gateway ──► system backends
                         ▲
                    Iris Redis
                 coop:agent:* + fleet (all system)
```

- **One connect path:** agents land in Iris as `coop:agent:*` and show up as fleet `role: system`.
- **No speaker role:** drop `FleetRole::Agent`; demo `agent-a` / `agent-b` become system members (peer backends when URLs exist via `COOP_PEERS_JSON` / Redis).
- **Gates:** authenticated actor whose `agent_id` is on the fleet roster may signal (replace `allows_speaker`).

**Work items**

1. **Merge Iris** into `feat/temporal-contract-pipeline-draft` — `crates/coop-store`, gateway bootstrap, `docs/STORE.md`; resolve conflicts; keep Temporal worker aside from fleet parsing.
2. **Collapse fleet roles** in `crates/coop-domain/src/fleet.rs` — only `System` going forward; legacy JSON `"agent"` → `System`; `demo_procurement_fleet` lists `agent-a` / `agent-b` as system; drop/alias `speakers()`.
3. **Seed as Redis backends when connected** — `COOP_PEERS_JSON` → `A2aPeer` via existing seed `put_agent`; principals stay AuthN; invocable only once `coop:agent:*` exists. No new backend kind.
4. **Temporal gate + roster** in `crates/coop-temporal/src/domain.rs` — all members on roster; membership check instead of `allows_speaker`; still require `procurement-orchestrator`.
5. **Docs** — FLEET / ARCHITECTURE / STRATEGY / PLAN_TEMPORAL / README: systems-only + Iris.

**Out of scope this pass:** Iris-backed connect persistence; collapsing principals into agents; Temporal Cloud / sequencer demo flags.

- [ ] Merge `feat/redis-cloud-store` (Iris); prod `COOP_REQUIRE_REDIS=1`; keep `coop-store` bootstrap in gateway
- [ ] Collapse `FleetRole::Agent` → `system` (legacy JSON `"agent"` deserializes as system); update `demo_procurement_fleet` + tests
- [ ] Temporal fleet: membership-based gate allow; stop requiring speakers; still require `procurement-orchestrator`
- [ ] Seed/connect former speakers as Iris `coop:agent:*` (`A2aPeer` via `COOP_PEERS_JSON` / connect) — no separate speaker registry
- [ ] Rewrite spine docs (FLEET / ARCHITECTURE / STRATEGY / PLAN_TEMPORAL / README) for systems-only + Iris

### Align fleets into agents

- [ ] **Fleets = groups of agents only** — a fleet is a named set of agent ids for shared communication / trust boundary (who may talk to whom), not a parallel type system with `agent` vs `system` roles
- [ ] Roster members always refer to Iris `coop:agent:*` (or connect registry); drop special-casing speakers vs backends in fleet model
- [ ] Gate allow + Temporal ACL = membership in the group; AuthN stays on principals/API keys
- [ ] Update [FLEET.md](./FLEET.md) + domain `Fleet` / `FleetRole` accordingly (collapse roles or delete role field)

### Other reconciliation

- [ ] Mark in-hub `procurement.sequence` as demo/dev only; Temporal = prod waits
- [ ] Prod Temporal → Cloud (compose Postgres stack = local demos only)
- [x] `POST /agents/connect` (in-memory registry upsert; Operator+) — Iris persistence still TODO
- [ ] Persist connect via Iris (`coop:agent:*` + API key mint) when store merges
- [ ] Persist A2A answers + Temporal artifacts (Redis and/or Redis Iris) — [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) · [REDIS_IRIS.md](./REDIS_IRIS.md)
- [ ] Stack Overflow MCP on A2A (OAuth vs secret) — [TODO_STACKOVERFLOW_MCP.md](./TODO_STACKOVERFLOW_MCP.md)
- [ ] Default Lindle outbound `tenantId` from `principal.tenant_id` when payload omits it
- [ ] Include `mcp` on demo/procurement fleet when `COOP_MCP_URL` is set
- [ ] Align or drop journey hops without routes (`clutch.read`, Exa Discover)
- [ ] Keep README + ARCHITECTURE as spine; PLAN_* as deep links

## Connect surface (today vs target)

| Endpoint | Today | Target |
|----------|-------|--------|
| `GET /.well-known/agent.json` | Ready | Keep |
| `POST /a2a` `message/send` | Ready (runtime call; result not stored) | Persist task/artifact — [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) |
| `GET /whoami` · `GET /fleets` | Ready | Keep |
| `POST /agents/connect` | In-memory upsert (`agents_http` / `a2a_peer` / `mcp` + card) | Persist to Iris; return API key |

## Tenant reminder

- `principal.tenant_id` — identity (API key / JWT)
- Fleet member `tenant` — roster label (not AuthZ yet)
- Lindle `tenantId` — deal data isolation
