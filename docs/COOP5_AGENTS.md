# Coop5. Agents

**Audience:** eng  
**Status:** implementation plan — **not coded yet**  
**Architecture:** [ARCHITECTURE.md](./ARCHITECTURE.md)  
**Source framework:** [Yarchi — The 5 levels of AI agents](https://x.com/undefinedKi/status/2104569496564367837) (`@undefinedKi`)

**Coop5. Agents** maps Coop’s A2A auth-hub architecture onto those five layers:

| # | Layer | One-liner (from the article) |
|---|--------|------------------------------|
| 1 | **Context** | What’s on the desk when you ask |
| 2 | **Loop** | Checklist vs “figure out the next step” |
| 3 | **Jev** | Front desk that sorts mail cheaply |
| 4 | **Harness** | Tools, keys, who checks the work |
| 5 | **Evals** | Same test every month — did it get better? |

They are **five layers of one system**, not five products. The model is the employee; these layers are everything around it.

Coop’s job stays the hub boundary from [ARCHITECTURE.md](./ARCHITECTURE.md): AuthN/Z + trust + skill→adapter routing + fleet roster + demo sequencer. Brains and deal data stay upstream.

```text
Speakers (agent-a / agent-b) · Temporal / service
        │
        ▼
   Coop hub  ←── Coop5. Agents layers that touch the hub
   AuthN · Trust · RBAC · Fleet · route · procurement.sequence
        │
        ▼
   Lindle (agents-http) · MAS · LangGraph (planned)
   Context packing · agentic loops · hop evals
```

---

## How Coop5. Agents fits the hub

| Coop architecture piece | Coop5 layer(s) |
|-------------------------|----------------|
| Opaque A2A `message/send` parts | **Context** (pass-through only) |
| `procurement.sequence` + `journey.rs` | **Loop** (checklist) |
| AuthN → Trust → AuthZ before dispatch | **Jev** (cheap gate) |
| Identity, RBAC, adapters, Agent Card, fleet, gates | **Harness** |
| Hub tests · (later) Langfuse | **Evals** |
| Lindle / MAS / LangGraph | Context + agentic Loop + hop Evals |
| Temporal | Durable Loop waits / fleet starts |

---

## Ownership matrix

| Layer | Coop implements | Leave upstream |
|-------|-----------------|----------------|
| 1. Context | Control-key contract + Agent Card guidance | Prompt packing, RAG, cache order |
| 2. Loop | Checklist stops + hop budget | LangGraph think/act · Temporal durability |
| 3. Jev | Auth / trust / RBAC / fleet gate | Model-cost classifier (optional later) |
| 4. Harness | **Primary Coop product** | Process sandboxes / domain secrets |
| 5. Evals | Behavioral hub tests | Golden model answers · Langfuse product |

---

## 1. Context

**Article:** decide what goes in the window, and where (stable first, changing last; disk = keep keys, not bodies).

**Coop answer:** Coop does **not** fill a model window. It brokers opaque JSON. Packing lives in Lindle / MAS / LangGraph ([TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md) · [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md)).

### Implementation (when coding)

1. Document caller control keys: `goal`, `done`, `on`, `fleet_id`, `dry_run`, `max_hops`, `sequence`, `steps`, `data`.
2. Extend Agent Card `description` with: opaque `message.parts`; no model packing in the hub.
3. Optional domain helper: resolve `fleet_id` from `params` or `parts[].data`.
4. Do not add/remove adapter skill lists mid-run on the hub.

### Example

```json
{
  "skill": "procurement.sequence",
  "target_agent": "procurement-orchestrator",
  "fleet_id": "procurement",
  "message": {
    "role": "user",
    "parts": [{
      "kind": "data",
      "data": {
        "goal": "draft MSA/DPA for review",
        "done": "human gate review_drafts reached",
        "on": "contract.pipeline.draft",
        "data": { "counterpartyA": "BuyerCo", "counterpartyB": "VendorCo" }
      }
    }]
  }
}
```

---

## 2. Loop

**Article:** workflow = written steps; loop = think → act → observe → decide with an **external** checker, stop rule, and budget.

**Coop answer:** Demo path is a **checklist** (`procurement.sequence` + [`journey.rs`](../crates/coop-application/src/journey.rs)). Agentic loops stay upstream. Durable gates/timers → Temporal ([PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md)).

### Implementation (when coding)

1. Keep existing stops: `human_gate`, hop error.
2. Add `max_hops` on the payload (default + clamp); emit `max_hops_exceeded` when truncated.
3. Never embed LangGraph in `coop-gateway`.
4. Production: Temporal starts fleet runs; agents signal gates.

| Part | Coop target |
|------|-------------|
| Goal | Caller `goal` / `on` |
| Checker | Hop success · human gate · upstream tests |
| Stop | Gate · error · `max_hops` |
| Budget | `max_hops` (demo) · Temporal (prod) |

---

## 3. Jev

**Article:** cheap front desk that only **picks** (route / drop / escalate); expensive path only when needed.

**Coop answer:** No model calls in Coop. The front desk is **policy**: AuthN → Trust → RBAC → (planned) Fleet → route. Fail closed before Lindle/MAS I/O.

### Implementation (when coding)

1. Fleet membership check after RBAC (see Harness).
2. Optional success metadata: `coop_admission` (`fleet_id`, `skill`, `target_agent`) — no secrets.
3. Keep skill / `target_agent` priority routing.
4. Optional later (outside hub): classifier before `Temporal.start`.

---

## 4. Harness

**Article:** agent = model + harness (containment, guides, sensors, permissions). Real protection = actions that **aren’t available**.

**Coop answer:** This is the hub product — identity, scopes, trust, adapters, card, fleet roster, demo/Temporal gates. Today fleet is **roster only** (not AuthZ yet) — [A2A_AUTH_AND_FLOW.md](./A2A_AUTH_AND_FLOW.md), [FLEET.md](./FLEET.md).

### Implementation (when coding)

1. Helpers: `is_speaker` / `is_member` on `Fleet`.
2. `authorize_call(fleets, fleet_id, principal, target)`:
   - Fleet: `fleet_id`, else sole fleet; multiple + no id → skip (compat)
   - Speaker must be `role: agent` (unless `Role::Service`)
   - `target_agent` (if set) must be on the fleet
3. Pass fleets into hub; gate after AuthZ, before dispatch.
4. Update FLEET / A2A auth docs when code lands.
5. Later: per-hop principal switching (SP-1 in [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md)).

---

## 5. Evals

**Article:** known-answer tasks + behavioral checks on **traces**; sample real failures; don’t trust an unchecked model judge.

**Coop answer:** Evaluate hub behavior (auth, fleet, routing, stops). Model golden sets → Lindle/LangGraph. Traces → [TODO_LANGFUSE.md](./TODO_LANGFUSE.md).

### Implementation (when coding)

1. Behavioral suite (e.g. `coop-tests/tests/layers_eval.rs`):
   - Reader denied `task.execute`
   - Non-speaker / bad target rejected (after fleet AuthZ)
   - Sequence stops at human gate
   - `max_hops` budget stop
   - Trust / admission fields on success
2. Langfuse (later): `skill`, `fleet_id`, `trust.band`, `backend.kind`, `agent_id`.

---

## Implementation order

1. **Harness / Jev** — fleet AuthZ  
2. **Loop** — `max_hops`  
3. **Context** — card + control-key contract  
4. **Evals** — behavioral suite  
5. **Observability** — Langfuse  
6. Keep LangGraph + prompt packing behind Lindle/MAS

---

## Related docs

| Doc | Role |
|-----|------|
| [ARCHITECTURE.md](./ARCHITECTURE.md) | Hub spine Coop5. Agents sits on |
| [FLEET.md](./FLEET.md) | Roster model |
| [A2A_AUTH_AND_FLOW.md](./A2A_AUTH_AND_FLOW.md) | Current auth hop |
| [TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md) · [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) | Upstream hop reasoning |
| [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) | Durable fleet starts |
| [TODO_LANGFUSE.md](./TODO_LANGFUSE.md) | Trace evals |

**Saved framework link:** https://x.com/undefinedKi/status/2104569496564367837
