# TODO — Architecture reconciliation (fundamentals hub)

**Status:** BC map published; code migration in progress  
**Spine:** [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md) · [ARCHITECTURE.md](./ARCHITECTURE.md) · [FLEET.md](./FLEET.md) · [README.md](../README.md)

## Workstreams — six total (2 per person)

| # | Workstream | TODO (checklist) | Plan / runbook | Pair with |
|---|------------|------------------|----------------|-----------|
| 1 | **Hub / fleet** | [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) (this file) | [BOUNDED_CONTEXTS](./BOUNDED_CONTEXTS.md) · [ARCHITECTURE](./ARCHITECTURE.md) · [FLEET](./FLEET.md) · [STORE](./STORE.md) | + Temporal |
| 2 | **Temporal** (*when* + pre-pilot) | [TODO_TEMPORAL.md](./TODO_TEMPORAL.md) | [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [PLAN_PREPILOT.md](./PLAN_PREPILOT.md) | + Hub |
| 3 | **LangGraph** (*how*) | [TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md) | [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) | + Procurement |
| 4 | **Procurement** (pilot hops) | [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) | [STRATEGY_PROCUREMENT.md](./STRATEGY_PROCUREMENT.md) | + LangGraph |
| 5 | **DevOps** (prod) | [TODO_DEVOPS.md](./TODO_DEVOPS.md) | [DEPLOY.md](./DEPLOY.md) · [ENV.md](./ENV.md) | + Platform |
| 6 | **Platform** (store · MCP · obs) | [TODO_PLATFORM.md](./TODO_PLATFORM.md) | [STORE.md](./STORE.md) · [PLAN_EXA.md](./PLAN_EXA.md) | + DevOps |

Suggested seats: **A** = Hub + Temporal · **B** = LangGraph + Procurement · **C** = DevOps + Platform.

## Bounded contexts (hub)

```mermaid
flowchart TB
  P[Principal] --> GW[Routing HubService]
  Redis[(Redis hub store)] --> GW
  GW --> L[agents-http]
  GW --> M[mas]
  GW --> Peer[peers]
  PROC[Process Temporal] -->|HTTP| GW
```

Language: connect-first Registry (not env seed). **Redis hub store** (not “Iris product”). Systems-only **fleet** membership. Identity trust gates `agent.register`.

## Checklist (hub / fleet)

### Speakers → Redis system backends

- [x] Redis hub store merged (`coop-store`); prod path uses `COOP_REQUIRE_REDIS=1` in deploy/compose when Redis configured
- [x] Collapse `FleetRole::Agent` → `system` (legacy JSON `"agent"` deserializes as system)
- [x] Temporal fleet: membership-based gate allow (`allows_member`)
- [x] HubService: fleet membership AuthZ before dispatch (Operator+; Service/Admin bypass)
- [x] Seed/connect peers as Redis `coop:agent:*` via `COOP_PEERS_JSON` / connect (persistence already on connect when store present)
- [x] Spine docs: BOUNDED_CONTEXTS · ARCHITECTURE · FLEET language

### Align fleets into agents

- [x] Fleets = named groups of agent ids (systems-only members)
- [x] Gate allow + Temporal ACL = membership (Temporal + hub dispatch)
- [x] Update FLEET.md + domain `Fleet` / `FleetRole`
- [x] Fleet lifecycle CRUD — `POST/PATCH /fleets`, `PUT/DELETE …/members`, `If-Match` ([PLAN_FLEETS.md](./PLAN_FLEETS.md)); Redis edge schema still [PLAN_REDIS](./PLAN_REDIS.md)
- [x] Identity · Assurance · Authorization — [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md) (full contract: assurance split, scoped fleets, fail-closed, audit, revocation, AuthN harden, signal actor bind; fleet lifecycle CRUD still [PLAN_FLEETS](./PLAN_FLEETS.md))
- [x] Redis hub redesign — [PLAN_REDIS.md](./PLAN_REDIS.md) (`schema=2`: fleet edges, fleet_grants SET, identity_revision, results/runs, audit STREAM; migrate off `:members`)
  - [x] Agent skills nested under `coop:agent:{id}:skills` (no global `coop:index:skill:*`)

### Hub leftovers

- [x] `POST /agents/connect` persists to Redis when store configured
- [x] Identity admin provision — [PLAN_IDENTITY_PROVISION.md](./PLAN_IDENTITY_PROVISION.md) (create principal + mint/revoke API keys; Inc 4)
- [ ] Mint/return API key on connect (optional, later)
- [ ] Default Lindle outbound `tenantId` from `principal.tenant_id`
- [x] Capability journey MCP pipe: `mcp-lindle` pull → `pipeworx` push (+ connect defaults; anonymous MCP secret OK)
- [ ] Include stdio MCP bridges (Kendrickjr / Zavora) when HTTP façade exists
- [x] Align unrouted hops — `1.discover` now routes to Exa `web_search_exa` (`clutch.read` was never routed); dry-run flags unsupported skills → [TODO_PLATFORM.md](./TODO_PLATFORM.md)

### BC migration (from plan)

- [x] docs-bc-map — [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md)
- [x] redis-ssot — `COOP_REQUIRE_REDIS` in compose + deploy when Redis configured
- [x] fleet-authz — HubService membership
- [x] systems-only-fleet — domain + store + demo fleet
- [x] extract-process-control — no Temporal in gateway; [PROCESS.md](./PROCESS.md)
- [x] sequencer-off-prod — `COOP_PROCUREMENT_ORCHESTRATOR` default false / TF default `0`
- [x] move-recipes — SoT in `coop-temporal`; demo mirror only in a2a
- [x] purge-deal-leakage — no counterparty fields in Temporal packages
- [x] connect-first — Identity `agent.register` + High trust; no env agent/fleet seed; `kind=mas`

## Connect surface

| Endpoint | Today | Target |
|----------|-------|--------|
| `GET /.well-known/agent.json` | Ready | Keep |
| `POST /a2a` `message/send` | Ready | Keep (+ membership AuthZ) |
| `GET /whoami` · `GET /fleets` | Ready | Keep |
| `POST /agents/connect` | Identity-gated; kinds `agents_http` · `mas` · `mcp` · `peer` | Optional key mint later |
| `/identity/principals*` · credential mint/revoke | Ready ([PLAN_IDENTITY_PROVISION](./PLAN_IDENTITY_PROVISION.md)) | Admin `policy:write` |

## Tenant reminder

- `principal.tenant_id` — identity  
- Fleet member `tenant` — roster label  
- Lindle `tenantId` — deal isolation  
