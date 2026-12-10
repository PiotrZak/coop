# Fleet domain (Coop)

**Status:** implemented  
**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) · [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)

## Idea

A **Fleet** lists who may talk through Coop. Two roles only:

| FleetRole | Meaning | Example |
|------|---------|---------|
| `agent` | Speaks on the fleet (same company / pilot principals) | `agent-a`, `agent-b` (demo keys) |
| `system` | Backend or orchestrator — **invoked**, not a speaker | `procurement-orchestrator`, `agents-http`, `mas`, `mcp` |

**Counterparties** (A/B on a deal) belong only on **contracts** (Lindle `counterpartyA` / `counterpartyB`), not in Fleet.

```text
Fleet "procurement"          ← one fleet for the Lindle-led pilot
  agents:   agent-a · agent-b              (company speakers / gate approvers)
  systems:  procurement-orchestrator
            agents-http   (Lindle — primary)
            mas           (optional support)
            mcp           (optional tools / Exa later)
```

## Composition rules (Lindle + MAS + MCP)

**Do not wire MCP “into” Lindle agents.** Register MCP on **Coop** as another `system` adapter (`POST /agents/connect` with `kind=mcp`, optional `fleet_id` + `for_agent`). Speakers call Coop; Coop routes `target_agent: mcp`. The public MCP URL (no secret) is advertised on the A2A Agent Card under `capabilities.extensions`.

| Question | Answer |
|----------|--------|
| Same company speakers? | Put them on **one fleet** as `role: agent` (shared pilot / company boundary). |
| Hold Lindle on one fleet? | Yes — list `agents-http` as `system` on that fleet. That is the Lindle-backed roster Temporal will use. |
| Mix MAS into a Lindle fleet? | Yes — add `mas` as another `system` on the **same** fleet. Journeys already hop to both (`agents-http` + `mas`). |
| Add MCP / Exa? | Add `mcp` as `system` when `COOP_MCP_URL` is set. Optional; not a second fleet. |
| Separate fleet per backend? | **No** — backends are systems on a fleet, not fleets themselves. Split fleets only for **different companies / pilots / trust boundaries**, not for Lindle vs MAS. |

```text
speakers (company) ──► Coop /a2a
                         │
                         ├─► agents-http  (Lindle)     primary deal path
                         ├─► mas          (MAS)        supportive debate / vote
                         └─► mcp          (MCP/Exa)    supportive tools
```

Temporal starts `fleetId=procurement` → reads this roster → systems = allowed `target_agent`s, agents = gate approvers. Mixing is roster composition, not a new product surface.

## Model

```text
Fleet { id, agents: [{ id, tenant, role: agent|system }] }
```

Helpers: `speakers()`, `systems()`, `get(id)`.

## Config

`COOP_FLEETS_JSON` — or default `procurement` when the sequencer is on.

```json
[{
  "id": "procurement",
  "agents": [
    {"id": "agent-a", "tenant": "tenant-a", "role": "agent"},
    {"id": "agent-b", "tenant": "tenant-b", "role": "agent"},
    {"id": "procurement-orchestrator", "tenant": "shared", "role": "system"},
    {"id": "agents-http", "tenant": "shared", "role": "system"},
    {"id": "mas", "tenant": "shared", "role": "system"},
    {"id": "mcp", "tenant": "shared", "role": "system"}
  ]
}]
```

Omit `mcp` (or `mas`) from the JSON when that adapter is not configured. The adapter registry still comes from env (`AGENTS_SERVICE_URL`, `MAS_BASE_URL`, `COOP_MCP_URL`); the fleet only declares which systems this pilot **may** invoke.

## HTTP

`GET /fleets` · `GET /fleets/{id}`

## Temporal starts fleets

Production runs: **Temporal starts a fleet** (see [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md)).

1. Start input includes `fleetId` (+ contract / data package).
2. Worker reads `GET /fleets/{fleetId}`.
3. **system** members → activity `target_agent`s; **agent** members → gate approvers.
4. Workflow id: `proc:{fleetId}:{contractId}`.

Fleet = roster; Temporal = durable starter / waiter; Coop `/a2a` = wire. Demos can still call `procurement.sequence` without Temporal.

## Non-goals

- No counterparty / side A·B in Fleet (only on contracts)
- No contract payloads
- Fleet does not dispatch by itself — Temporal or callers use `/a2a`
