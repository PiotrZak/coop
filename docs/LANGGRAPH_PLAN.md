# LangGraph overlay implementation plan

This is the build plan for the design in [LANGGRAPH.md](./LANGGRAPH.md). Do not implement until that spec is the working agreement. Do not restore `procurement.sequence` as a graph.

**Branch:** `feat/langgraph`  
**Crate:** `coop-graph`  
**First example:** G1 on `agents-http` for `contract.draft` and `contract.dpa`

Items marked **proposed** are the recommended implementation surface. They follow existing Coop HTTP / Redis patterns. They were not separately locked as product decisions.

---

## 1. Goal

Add a Redis-defined skill overlay runner so Coop can extend a named agent's skill with a compiled in-hop graph, then ship G1 as the first override overlay.

Callers and Temporal keep calling one skill. Temporal still owns waits. Lindle Agents still own template drafting and deal grain state.

## 2. Non-goals

- Temporal replacement, Redis-only `awaiting_gate`, or LangGraph checkpointer resume
- Restoring the demo sequencer or letting a graph run `contract.request` → `contract.draft` → `contract.dpa`
- Auto-attaching overlay skills to every compatible agent
- Fleet-scoped overlay bindings in v1
- LLM drafting nodes in G1 v1
- Historical Neo4j MSA lookup (current Agents `contract.read` is grain memory)
- G2 / G3 in the first implementation slice
- Boot-seeding graphs or overlays

## 3. Confirmed design

- Graphs and overlay bindings live in Redis.
- Binding is `agent + skill`. Default `mode` is `fill`. `override` is explicit.
- Overlay skills appear on the Agent Card, marked overlay.
- Nested port AuthZ uses the original caller. Ports may target another same-fleet agent.
- Overlay writes use `agent:register` + High, same as `agents.connect`.
- v1 runner: shared state, linear/conditional edges, compile-on-load, no checkpointer.
- Public G1 skills stay `contract.draft` and `contract.dpa`. Those `agents-http` bindings use override.
- G1 calls native Agents for templates, with overlay bypass.
- Runner off / graph cannot run: fall back to current Agents routes.
- Same `contractId` across request / draft / dpa.
- `needs_clause_review` is a hop payload. Temporal still waits.

## 4. Proposed surface

### Redis keys (proposed)

```text
coop:graph:{id}                         STRING/JSON  graph definition
coop:index:graphs                       SET          graph ids
coop:overlay:{agent_id}:{skill}         STRING/JSON  binding
coop:agent:{agent_id}:overlays          SET          overlay skill ids for that agent
coop:index:overlays                     SET          overlay Redis keys
```

Do not store deal aggregates, counterparties, or HITL wait state on these keys.

### HTTP (proposed)

All writes: `agent:register` + High. Reads of definitions can follow connect-level operator access; they must not leak backend secrets.

| Method & path | Purpose |
| --- | --- |
| `PUT /graphs/{id}` | Create or replace a graph definition, then compile |
| `GET /graphs/{id}` | Read a graph definition |
| `DELETE /graphs/{id}` | Delete a graph if no overlay still binds it |
| `PUT /agents/{id}/overlays/{skill}` | Create or replace a binding |
| `GET /agents/{id}/overlays` | List bindings for one agent |
| `DELETE /agents/{id}/overlays/{skill}` | Remove a binding |

Gateway boot stays connect-first. After `agents-http` is connected, an operator writes graph `g1` and the two G1 bindings.

### Graph / binding JSON (proposed)

Graph:

```json
{
  "id": "g1",
  "entry": "ingest",
  "max_steps": 16,
  "nodes": [
    { "id": "ingest", "kind": "ingest" },
    { "id": "band", "kind": "volume_band" },
    { "id": "templates", "kind": "port", "port": "native_draft" },
    { "id": "sections", "kind": "draft_sections" },
    { "id": "check", "kind": "consistency_check" },
    { "id": "interrupt", "kind": "clause_interrupt" }
  ],
  "edges": [
    { "from": "ingest", "to": "band" },
    { "from": "band", "to": "templates" },
    { "from": "templates", "to": "sections" },
    { "from": "sections", "to": "check" },
    { "from": "check", "to": "interrupt", "when": "needs_review" },
    { "from": "check", "to": "done", "when": "ok" }
  ]
}
```

G1 draft binding:

```json
{
  "agent": "agents-http",
  "skill": "contract.draft",
  "graph": "g1",
  "mode": "override",
  "ports": {
    "native_draft": {
      "agent": "agents-http",
      "skill": "contract.draft",
      "bypass_overlay": true
    },
    "prior_contract": {
      "agent": "agents-http",
      "skill": "contract.read"
    }
  }
}
```

`contract.dpa` uses the same graph with `native_draft` mapped to native `contract.dpa`.

### Runner off (proposed)

`COOP_GRAPH=0` disables the overlay runner. Override bindings with a native skill fall back to that native skill. Fill-only overlay skills then fail as unsupported.

## 5. Current insertion points

| Area | File | Why it changes |
| --- | --- | --- |
| Workspace | `Cargo.toml` | Add `crates/coop-graph` |
| Skill resolve | `crates/coop-a2a/src/agent_backend.rs` | `resolve` / `best_for_skill` / `skill_catalog` today require native `supports(skill)` |
| Dispatch | `crates/coop-a2a/src/hub/mod.rs` | After AuthZ + fleet check, choose overlay vs native forward |
| Agent Card | `crates/coop-a2a/src/card.rs` | Catalog must include overlay skills, marked overlay |
| HTTP | `crates/coop-a2a/src/bin/gateway.rs`, `http/` | Graph and overlay CRUD |
| Redis | `crates/coop-store/src/keys.rs` and a new store module | Persist graphs and bindings |
| Native Agents routes | `crates/coop-registry/src/backends/lindle.rs` | Unchanged public catalog; G1 ports reuse these routes |
| Node kinds | `crates/coop-graph/src/kinds/` | Compiled instruction set. Compile and run look up this module |
| Temporal hops | `crates/coop-temporal/src/workflows/mod.rs`, `domain.rs` | Keep three public hops. `needs_clause_review` must stay non-error |
| Contract id | `ContractPipelineInput.hop_data` | Include the same `contractId` on every draft hop |

## 6. Phases

### L1a — crate, store, compile-on-load

- Add `coop-graph` with graph/binding types, validation, and a linear/conditional runner.
- Keep compiled node kinds in `crates/coop-graph/src/kinds/`. Compile and run look up that module.
- Persist graphs and overlays in Redis. Load and compile on write and on gateway boot.
- Reject graphs that exceed `max_steps`, miss the entry node, or name unknown node kinds.
- No hub dispatch change yet.

### L1b — overlay dispatch, catalog, card, writes

- After AuthZ, apply fill/override dispatch.
- Effective skill catalog includes fill overlay skills.
- Nested ports re-AuthZ as the original caller, honor same-fleet targets, and bypass overlay when the port says so.
- Agent Card lists overlay skills, marked overlay.
- Graph/overlay HTTP writes require `agent:register` + High.
- Tests: fill forwards when native skill exists; fill runs when native skill is missing; override runs even when native skill exists; missing skill and missing overlay rejects; overlay port recursion is blocked; unauthorized overlay write is denied.

### L1c — G1 overlay

- Ship graph `g1` and `agents-http` override bindings for `contract.draft` and `contract.dpa`.
- G1 ingest + volume band, then native Agents template port with bypass, then `draft.sections`.
- Require `contractId` on G1 hops.
- Runner off / compile failure falls back to native Agents for those override skills.
- `contract.request` remains a native hop.
- Tests: public `POST /a2a` `contract.draft` returns Agents template fields plus `draft.sections`; native port is not re-entered as overlay; fallback path matches current Agents output.

### L2 — DPA vs prior MSA

- On `contract.dpa`, read the same `tenantId` + `contractId` through `contract.read`.
- Compare volume / tier / category against the MSA grain snapshot.
- Surface mismatches on the hop artifact.
- Test with a shared `contractId` after a draft hop. Do not claim Neo4j historical lookup.

### L3 — interrupt payload

- Optional `clause_interrupt` returns `needs_clause_review`, `mismatches`, and `review_prompt`.
- `hop_status_from_artifact` keeps that status non-error.
- `ContractPipeline` still waits at `human.review_drafts`.
- `GateDecision(changes)` re-runs the three public hops with `review_comment`; G1 receives that comment.

### L4 — G2 / G3 (later)

- Overlay `lindle.negotiate` and MAS `negotiate.execute` / `vote` only after G1 is verified.
- Default mode stays `fill` unless a later decision sets override.
- No auto-attach.

### L5 — Temporal ownership check

- Confirm `coop-temporal` still owns waits, timers, and `GateDecision`.
- Confirm no graph sequences the three draft skills or waits for a human.

## 7. Verification checklist

### Unit

- [x] Graph compile rejects missing entry, unknown node, and oversized `max_steps`
- [x] Runner executes linear nodes and a simple conditional edge
- [x] Runner stops at `max_steps`
- [x] Fill mode forwards when the agent has the native skill
- [x] Fill mode runs the graph when the agent lacks the native skill
- [x] Override mode runs the graph even when the native skill exists
- [x] No native skill and no overlay returns the current unsupported-skill error
- [x] Overlay write without `agent:register` + High is denied
- [x] Nested port AuthZ uses the original caller and rejects a cross-fleet port target
- [x] Native port with `bypass_overlay` does not re-enter G1
- [x] Agent Card includes overlay skills and marks them overlay
- [ ] `needs_clause_review` is not a hop error
- [x] G1 output includes Agents template fields and `draft.sections`

### Integration

- [x] Redis round-trip for graph + binding, then gateway reload compiles them
- [x] `POST /a2a` `contract.draft` on `agents-http` with G1 override returns one hop artifact
- [x] Same `contractId` on request / draft / dpa hits one Agents grain
- [ ] `contract.dpa` G1 reads the prior MSA grain and reports a seeded mismatch
- [x] Runner off: `contract.draft` matches current Agents route output
- [ ] Overlay skill missing from an unbound agent stays absent from routing and the card
- [ ] `ContractPipeline` still runs `contract.request` → `contract.draft` → `contract.dpa` → `human.review_drafts`
- [ ] `GateDecision(changes)` re-runs those hops with `review_comment`

### Manual

- [x] Connect `agents-http`, write `g1` and the two bindings, then call `POST /a2a`
- [ ] Start `ContractPipeline` with live hops (`COOP_DRY_RUN=0`) and the same `contractId`
- [ ] Confirm Temporal UI still waits at `human.review_drafts`
- [ ] Signal `changes` once and confirm G1 re-runs with the comment
- [ ] Confirm a graph that tries to call request then draft then dpa is rejected at compile or dispatch

## 8. Out of this plan until asked

- Coding `coop-graph` (this document is the plan)
- G2 / G3 overlays
- LLM provider choice
- Checkpointer
- Fleet-scoped bindings
- Changing Temporal workflow topology
- Generic parameterized node kinds (`require`, `copy`, `band`, `merge`, `collect`) and rewriting G1 onto those tools. The kinds module is the later home for that option. Current G1 kinds stay `ingest`, `volume_band`, and `draft_sections`.
