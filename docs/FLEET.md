# Fleet domain (Coop) — Registry BC

**Status:** systems-only roster  
**Related:** [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md) · [ARCHITECTURE.md](./ARCHITECTURE.md) · [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) · [STORE.md](./STORE.md)

## Idea

A **Fleet** is a named set of **agent ids** for a company / pilot trust boundary. Every roster member is a **system** (invocable adapter, peer, or gate actor id). Principals AuthN separately; **membership** authorizes dispatch and Temporal gates.

**Counterparties** (A/B on a deal) belong only on **contracts** (Lindle), not in Fleet.

```text
Fleet "ProcureIQ"          ← one fleet for the Lindle-led pilot (all role: system)
  agent-a · agent-b              (demo gate actors / peers when connected)
  procurement-orchestrator       (optional demo sequencer)
  agents-http                    (Lindle — primary)
  mas                            (optional)
  mcp                            (optional)
```

## Composition rules

| Question | Answer |
|----------|--------|
| Same company actors? | One fleet; list their agent ids as members. |
| Hold Lindle on a fleet? | List `agents-http` as a member. |
| Mix MAS? | Add `mas` on the **same** fleet. |
| Add MCP / Exa? | Add `mcp` when configured — not a second fleet. |
| Separate fleet per backend? | **No** — split only for different companies / pilots. |

```text
Principal AuthN ──► Routing /a2a
                         │ membership check
                         ├─► agents-http  (Lindle)
                         ├─► mas
                         └─► mcp
```

## Model

```text
Fleet { id, agents: [{ id, tenant, role: system }] }
```

Legacy JSON `"role":"agent"` deserializes as `system`. Helpers: `members()`, `contains(id)`, `systems()` / `speakers()` aliases.

## Config

`COOP_FLEETS_JSON` — or demo `ProcureIQ` when the **demo sequencer** is on (`COOP_PROCUREMENT_ORCHESTRATOR=1`).

```json
[{
  "id": "ProcureIQ",
  "agents": [
    {"id": "agent-a", "tenant": "tenant-a", "role": "system"},
    {"id": "agent-b", "tenant": "tenant-b", "role": "system"},
    {"id": "agents-http", "tenant": "shared", "role": "system"},
    {"id": "mas", "tenant": "shared", "role": "system"}
  ]
}]
```

Adapter registry still comes from env / connect (`RegistrySeed`); the fleet declares which ids this pilot **may** invoke.

## HTTP

`GET /fleets` · `GET /fleets/{id}` · `POST /agents/connect` (optional `fleet_id`)

Process (Temporal) loads fleets via these endpoints — not via shared Rust types in the gateway.
