# Fleet domain (Coop)

**Status:** implemented  
**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)

## Idea

A **Fleet** lists who may talk through Coop. Two roles only:

| FleetRole | Meaning | Example |
|------|---------|---------|
| `agent` | Speaks on the fleet | `agent-a`, `agent-b` (demo keys) |
| `system` | Orchestrator or backend — invoked, not a speaker | `procurement-orchestrator`, `agents-http`, `mas` |

**Counterparties** (A/B on a deal) belong only on **contracts** (Lindle `counterpartyA` / `counterpartyB`), not in Fleet.

```text
Fleet "procurement"
  agents:   agent-a · agent-b
  systems:  procurement-orchestrator · agents-http · mas
```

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
    {"id": "mas", "tenant": "shared", "role": "system"}
  ]
}]
```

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
