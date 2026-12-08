# TODO — Architecture reconciliation (fundamentals hub)

**Status:** plan documented; not fully implemented  
**Spine:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [FLEET.md](./FLEET.md) · [README.md](../README.md) (Architecture reconciliation)  
**Related:** [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [STORE.md](./STORE.md) (on `feat/redis-cloud-store`) · [PLAN_EXA.md](./PLAN_EXA.md)

## Goal

Reconcile Coop to fundamentals: **observe current → diff vs desired → act**.

1. Know who is calling (AuthN + trust + RBAC)
2. Know who may speak / who is invoked (Iris + fleet)
3. Route one skill securely
4. Temporal owns durable waits; Lindle owns deal truth

## BEFORE → AFTER

| Dimension | BEFORE | AFTER |
|-----------|--------|--------|
| Orchestration | Sequencer **and** Temporal | Temporal only in prod; sequencer = demo/dry_run |
| Registry | Env + memory (± Iris) | Iris required in prod |
| Temporal ops | Local Postgres + server | Temporal Cloud in prod |
| Gateway | Auth + route + demo orchestration | Auth + route + registry only |

## Fleet composition (do this)

One fleet per **company / pilot**, not per backend.

```text
Fleet "procurement"
  agents:  company speakers (gate approvers)
  systems: agents-http (Lindle — primary)
           mas        (optional support)
           mcp        (optional tools / Exa)
           procurement-orchestrator
```

- Do **not** wire MCP into Lindle agents — register MCP on Coop, list as `system`.
- Mixing MAS into a Lindle fleet = add `mas` on the **same** roster.
- Split fleets only for different companies / trust boundaries.

## Checklist

- [ ] Merge `feat/redis-cloud-store` (Iris); prod `COOP_REQUIRE_REDIS=1`
- [ ] Mark in-hub `procurement.sequence` as demo/dev only; Temporal = prod waits
- [ ] Prod Temporal → Cloud (compose Postgres stack = local demos only)
- [ ] Document / implement easy agent connect (`POST /agents/connect` → Iris) — **not built today**
- [ ] Default Lindle outbound `tenantId` from `principal.tenant_id` when payload omits it
- [ ] Include `mcp` on demo/procurement fleet when `COOP_MCP_URL` is set
- [ ] Align or drop journey hops without routes (`clutch.read`, Exa Discover)
- [ ] Keep README + ARCHITECTURE as spine; PLAN_* as deep links

## Connect surface (today vs target)

| Endpoint | Today | Target |
|----------|-------|--------|
| `GET /.well-known/agent.json` | Ready | Keep |
| `POST /a2a` `message/send` | Ready (runtime call) | Keep |
| `GET /whoami` · `GET /fleets` | Ready | Keep |
| `POST /agents/connect` | **Missing** | Write principal + fleet member to Iris; return API key |

## Tenant reminder

- `principal.tenant_id` — identity (API key / JWT)
- Fleet member `tenant` — roster label (not AuthZ yet)
- Lindle `tenantId` — deal data isolation
