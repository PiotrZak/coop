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
| Add MCP / Exa? | Connect `kind=mcp` onto the same fleet — not a second fleet. |
| Separate fleet per backend? | **No** — split only for different companies / pilots. |
| Env fleet JSON? | **No** — `COOP_FLEETS_JSON` ignored; use connect `fleet_id`. |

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

Rosters are built by **Identity-gated connect** (Lindle first, then MAS), not env seed:

```bash
# Service key → TrustScore High + agent:register
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"agents_http","base_url":"…","auth_secret":"…","fleet_id":"procurement"}'

curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"mas","base_url":"…","auth_secret":"…","fleet_id":"procurement"}'
```

Shape in Redis / API:

```json
{
  "id": "procurement",
  "agents": [
    {"id": "agents-http", "tenant": "shared", "role": "system"},
    {"id": "mas", "tenant": "shared", "role": "system"}
  ]
}
```

## HTTP

`GET /fleets` · `GET /fleets/{id}` · `POST /agents/connect` (optional `fleet_id`) — AuthZ via Identity `agent.register`

Process (Temporal) loads fleets via these endpoints — not via shared Rust types in the gateway.
