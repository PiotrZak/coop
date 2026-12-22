# Fleet domain (Coop) — Registry BC

**Status:** systems-only roster · **Target:** [PLAN_FLEETS.md](./PLAN_FLEETS.md)  
**Related:** [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md) · [ARCHITECTURE.md](./ARCHITECTURE.md) · [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) · [STORE.md](./STORE.md) · [RESEARCH_FLEETS.md](./RESEARCH_FLEETS.md)

## Idea

A **Fleet** is a named set of **agent ids** for a company / pilot **trust boundary**. Principals AuthN separately; **membership** authorizes Hub dispatch and Temporal gate/run ops.

**Counterparties** (A/B on a deal) belong only on **contracts** (Lindle), not in Fleet.

```text
Fleet id "procurement"   name "ProcureIQ"
  agents-http · mas · mcp-lindle · pipeworx · procurement-orchestrator
  mcp-enterprise-proc · mcp-zavora-proc · mcp-zavora-supplier
  exa   (optional; connect-first web search/fetch)
```

`mcp-lindle` = tenant graph **source**; `pipeworx` = OCDS **sink**. `exa` = web search/fetch MCP, backs the journey's `1.discover` hop ([PLAN_EXA](./PLAN_EXA.md)). Capability journey runs pull→push before Discover ([TODO_PROCUREMENT](./TODO_PROCUREMENT.md)). Connect + bridges: [PLAN_MCP_PROCUREMENT.md](./PLAN_MCP_PROCUREMENT.md).

## Composition rules

| Question | Answer |
|----------|--------|
| Same company actors? | One fleet; list their agent ids as members. |
| Hold Lindle on a fleet? | List `agents-http` as a member. |
| Mix MAS / MCP? | Same fleet — not a second fleet per backend. |
| Env fleet JSON? | **No** — `COOP_FLEETS_JSON` ignored. |
| Authority? | **Registry** (Redis/memory = projections). See [PLAN_FLEETS](./PLAN_FLEETS.md). |

## Model (current → target)

**Today (shipped):**

```text
Fleet { id, agents: [{ id, tenant, role: system }] }
```

**Target (plan):** `name`, `status` (Active|Suspended|Archived), `revision`, member `status` (Active|Suspended), membership as edges — full schema in [PLAN_FLEETS §3](./PLAN_FLEETS.md).

Legacy JSON `"role":"agent"` still deserializes as `system`.

## How fleets are created

**Today:** no `POST /fleets`. Connect with `fleet_id` **implicitly creates** the fleet if missing and adds the agent.

```bash
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"agents_http","base_url":"…","auth_secret":"…","fleet_id":"procurement"}'
```

**Target:** explicit `POST /fleets` first, then connect / `PUT …/members/{agent}` to join. Connect to unknown fleet → 404. Full flow: [PLAN_FLEETS §3](./PLAN_FLEETS.md).

## HTTP

**Today:** `GET /fleets` · `GET /fleets/{id}` · `POST /agents/connect` · `/fleets/{id}/runs*`  

**Target:** `POST /fleets` · AuthN on reads · `PUT/DELETE /fleets/{id}/members/{agent}` · `If-Match` · membership on runs — [PLAN_FLEETS §7](./PLAN_FLEETS.md).

Process loads fleets via HTTP — never creates them.
