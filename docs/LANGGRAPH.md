# LangGraph Implementation & HITL Integration

> **Rule:** **In-hop graph execution lives in the `coop-graph` crate as Redis-defined skill overlays.** `coop-gateway` (`coop-a2a`) authenticates, authorizes, and dispatches one skill. If the named agent has an overlay for that skill, `coop-graph` runs the bound graph and returns one hop artifact. **Human/agent HITL gates are authenticated by `coop-a2a`. Durable waits, timers, and `GateDecision` live in `coop-temporal`.** Redis stores graph definitions, overlay bindings, hop results, and run status. Redis is not a gate-resume store.

Coop has no official Rust LangGraph library. v1 is a Rust runner that uses LangGraph ideas: named nodes, edges, shared hop state, and compile-on-load. Graphs are data. Bindings decide which agent+skill runs which graph.

In-hop draft payloads may pass through Coop. Lindle remains deal persist and source of truth. Coop does not store counterparties or contract aggregates.

Implementation order and tests: [LANGGRAPH_PLAN.md](./LANGGRAPH_PLAN.md). Hands-on L1 checks: [LANGGRAPH_TEST.md](./LANGGRAPH_TEST.md).

---

## 1. Architecture & Responsibility Split

| Layer | Owner | Responsibility |
| --- | --- | --- |
| **Auth Hub, Gate & Routing** | `coop-gateway` (`coop-a2a`) | AuthN (mTLS / OIDC JWT / API key), RBAC, `AssuranceLevel`, fleet membership, `bind_signal_actor`, tenant alignment, audit, and one-skill dispatch. |
| **HITL Wait State** | `coop-temporal` | Durable waits, `GATE_TIMEOUT` timers, `wait_condition`, `GateDecision` / `AnswerBatch` signals, and child-workflow handoffs. |
| **Result / Run Records** | `coop-a2a` + `coop-store` | Persist hop results and Temporal run status in Redis (`coop:result:*` / `coop:run:*`). |
| **Graph & overlay data** | `coop-store` | Persist graph definitions and `agent + skill` overlay bindings. |
| **In-Hop Reasoning** | **`coop-graph`** | Compile and run a bound overlay graph inside one skill hop. Ports call mapped backends. |

An overlay is **one public skill hop**. It may call native backend skills as ports. It does not own a journey, a human wait, or a sequence of public hops.

---

## 2. Skill overlays

Today a skill call is AuthZ, then one backend dispatch. An overlay keeps that public shape. The caller still asks for one skill on one target agent.

### Graph vs binding

| Record | What it is | What it does not do |
| --- | --- | --- |
| **Graph definition** | Reusable recipe: nodes, edges, ports, output mapping | Does not name an agent or grant a skill |
| **Overlay binding** | Explicit allow-list: `agent + skill + graph + mode + port map` | Does not auto-attach to every compatible agent |

A graph never attaches itself. An overlay exists only where we bind graph + skill + named agent. Agents that should not expose that skill have no binding.

v1 bindings are **`agent + skill`**. Fleet still decides who may call. Fleet-scoped overlays are out of v1: skills today are per agent.

### Modes

`mode` lives on the binding. Default is **`fill`**.

| Mode | When the graph runs | When Coop forwards the native skill |
| --- | --- | --- |
| **`fill`** (default) | The agent does not natively support the skill | The agent already implements the skill |
| **`override`** | Always, even if the agent already implements the skill | Only when the overlay runner is off or the graph cannot run, and the agent has the native skill |

Override is explicit. G1 uses override on `agents-http` for `contract.draft` and `contract.dpa` because those skills already exist.

### Dispatch after AuthZ

```text
resolve target agent and skill
  → if overlay exists and mode == override: run graph
  → else if agent natively supports the skill: forward
  → else if overlay exists and mode == fill: run graph
  → else: reject (agent does not support skill)
```

No silent attach and no fleet-wide default.

Fill overlays add the skill to that agent's effective catalog, so `target_agent` routing, `best_for_skill`, and the Agent Card can see it.

### Ports

The binding names the backends the graph may call. The same graph can extend different agents because the port map is per overlay.

- Nested port calls re-enter hub AuthZ as the **original caller**.
- A port may target another agent on the **same fleet**.
- A port that would re-enter the same overlay must use **native dispatch** (overlay bypass). Otherwise override would recurse.

Public skill and port skill are different layers. Callers enter G1 through public `contract.draft`. G1's draft node calls native Agents `contract.draft` with overlay bypass.

### Agent Card and writes

- Overlay skills appear on the hub Agent Card, marked overlay.
- Writes use the same gate as `POST /agents/connect`: `agent:register` + High assurance.
- Gateway boot does not seed graphs or overlays. After an agent is connected, an operator writes the graph and binding.

### Sequencer boundary

The deleted `procurement.sequence` agent ran a journey. An overlay runs one hop.

| Question | Overlay graph | Deleted sequencer |
| --- | --- | --- |
| Public call | One skill | `procurement.sequence` |
| Scope | One hop | Many hops / agents |
| Human wait | Temporal gate after the hop | Easy to hide inside the sequence |
| Who is extended | Named agent + skill | Whole journey |
| Allowed node I/O | Mapped backend ports | Any recipe hop |

Complexity is not the safeguard. A rich graph that still calls `contract.request`, then `contract.draft`, then `contract.dpa` is the sequencer again. The safeguard is hop scope. Temporal still owns order, waits, and `GateDecision`.

---

## 3. Where the Gate Lives

HITL gating is **authenticated and authorized by `coop-a2a`**. The wait itself is a Temporal workflow.

| Concern | Owner | Entrypoint |
| --- | --- | --- |
| Start / signal / read a run | `coop-a2a` HTTP facade | `POST /fleets/{id}/runs`, `POST /fleets/{id}/runs/{workflow_id}/signal`, `GET /fleets/{id}/runs/{workflow_id}` |
| Durable wait, timers, redo | `coop-temporal` | `ctx.wait_condition`, `GATE_TIMEOUT`, `GateDecision` |
| Graph interrupt payload | `coop-graph` | Stateless hop result such as `status: "needs_clause_review"` |

A Redis-only `awaiting_gate` resume path is out of current scope.

`needs_clause_review` is a successful hop payload. `hop_status_from_artifact` treats it as non-error, so `ContractPipeline` still reaches `human.review_drafts`.

---

## 4. How G1 Connects to `ContractPipeline` & `GateDecision`

Public skill names stay `contract.draft` and `contract.dpa`. There is no new public draft skill. `contract.request` stays a normal Agents hop.

```mermaid
sequenceDiagram
    participant Caller as Caller / UI
    participant Coop as coop-gateway
    participant Graph as coop-graph G1
    participant Agents as agents-http native
    participant Temp as Temporal ContractPipeline

    Caller->>Coop: POST /fleets/{id}/runs (ContractPipeline)
    Coop->>Temp: start_workflow(ContractPipeline)
    Temp->>Coop: POST /a2a (contract.request)
    Coop->>Agents: native contract.request
    Temp->>Coop: POST /a2a (contract.draft)
    Coop->>Graph: overlay override on agents-http
    Graph->>Agents: native contract.draft (overlay bypass)
    Graph-->>Temp: draft + optional status=needs_clause_review
    Temp->>Coop: POST /a2a (contract.dpa)
    Coop->>Graph: overlay override on agents-http
    Graph->>Agents: native contract.dpa + contract.read
    Graph-->>Temp: dpa + optional review payload
    Note over Temp: Suspends at human.review_drafts (GATE_TIMEOUT)
    Caller->>Coop: POST /fleets/{id}/runs/{wf}/signal (GateDecision)
    Coop->>Temp: signal GateDecision(approve | reject | changes)
    alt decision == changes (1 redo allowed)
        Temp->>Coop: re-run contract.request + contract.draft + contract.dpa with review_comment
        Temp-->>Temp: Return to human.review_drafts gate
    else decision == approve / reject
        Temp-->>Caller: Complete or Reject
    end
```

If the overlay runner is off, or the G1 graph cannot run, Coop forwards `contract.draft` / `contract.dpa` to the current Agents routes. Worker `COOP_DRY_RUN=1` stubs Temporal hops, so G1 does not run on that path.

Always pass the same `contractId` across `contract.request`, `contract.draft`, and `contract.dpa`. Agents grain key is `{tenantId}:{contractId}`. A missing id mints a new `ctr-draft` / `ctr-dpa` id.

### Why LangGraph Interrupts Feed Temporal Gates
1. **Stateless in-hop execution in `coop-graph`**: If G1 triggers an optional `clause_interrupt`, the runner returns `status: "needs_clause_review"` with the drafted clauses and flagged mismatches.
2. **Temporal owns the wait**: `ContractPipeline` (`crates/coop-temporal/src/workflows/mod.rs`) suspends durably at `pending_gate = "human.review_drafts"` via `ctx.wait_condition(|s| s.gate.is_some())` with `GATE_TIMEOUT`.
3. **Coop gates the human signal**: `POST /fleets/{id}/runs/{workflow_id}/signal` (`fleet_signal` in `crates/coop-a2a/src/temporal_fleet.rs`) enforces `Scope::FleetRunSignal`, fleet membership, and `bind_signal_actor` (`actor == caller` unless scoped Service/Admin).
4. **One redo on `changes`**: `GateDecisionKind::strategy()` (`crates/coop-temporal/src/domain.rs`) maps:
   - `approve` → `GateStrategy::Complete`
   - `reject` → `GateStrategy::Reject`
   - `changes` → `GateStrategy::RedoDraft { comment }` — re-runs `contract.request`, `contract.draft`, and `contract.dpa` once with `review_comment`, then waits again at `human.review_drafts`.

---

## 5. Graph Specifications (L1–L4)

### v1 runner

| LangGraph idea | v1 | Later |
| --- | --- | --- |
| Shared state | Hop state bag passed node to node | Typed schemas per graph |
| Nodes | Named steps | LLM nodes when a provider is chosen |
| Edges | Linear, plus simple conditionals | Broader branching |
| Compiled graph | Validate and freeze on load from Redis | Versioned compiles |
| Node kinds | Compiled tools in `crates/coop-graph/src/kinds/` | Generic parameterized glue kinds (later option) |
| Checkpointer | No. Hop is stateless; Temporal owns waits | Only if one hop must survive mid-graph crash |
| Interrupt | Return `needs_clause_review`; Temporal waits | No LangGraph resume loop |
| Cycles / loops | Hard `max_steps` cap | Bounded retries |
| Subgraphs | No | Reusable node packs |

Graphs and overlay bindings are Redis data. The runner executes only the compiled node kinds in `coop-graph`. v1 kinds are `noop`, `assign`, `port`, `ingest`, `volume_band`, and `draft_sections`. A graph cannot invent a new kind at write time.

**Later option:** keep the kinds module, then add generic parameterized tools such as `require`, `copy`, `band`, `merge`, and `collect`, and express G1 as a graph of those tools. That work is deferred so the current overlay path can finish first.

### G1 — Contract & DPA overlay (`agents-http`: `contract.draft` / `contract.dpa`)

Option B: Agents already draft templates. G1 extends those routes. It does not replace them.

**Bindings:** `agents-http` + `contract.draft` and `agents-http` + `contract.dpa`, graph `g1`, mode `override`.

**Nodes:** `ingest_data_package` → `resolve_volume_band` → native template port → `draft_sections` → `consistency_check` → optional `clause_interrupt`.

**Ports (bypass overlay on native draft/dpa):**
- `contract.draft` → native Agents `POST /agents/contract/draft`
- `contract.dpa` → native Agents `POST /agents/contract/dpa`
- prior MSA → native Agents `contract.read` for the same `tenantId` + `contractId`

Agents today already ingest the data package, resolve `volumeBand` from `recordCount`, fill hardcoded MSA/DPA templates, and return `draftBody`, a `clauses` object, and a PDF.

Agents today do not load a prior MSA from Neo4j (`contract.read` returns the in-memory grain JSON), compare DPA vs MSA for volume/tier/category drift, return structured `draft.sections`, or return `needs_clause_review`.

**DPA (L2):** When `skill == "contract.dpa"`, load the prior MSA for the same `contractId` via `contract.read` and flag volume, tier, or category mismatches. Current Agents `GET /agents/contract/{tenantId}/{contractId}` is grain memory for that id, not a historical Neo4j contract lookup.

**Interrupt contract (L3):** When `consistency_check` or policy rules require human review, return:

```json
{
  "status": "needs_clause_review",
  "draft": { "sections": [...] },
  "mismatches": ["volume_band_drift"],
  "review_prompt": "Verify liability cap against prior MSA"
}
```

**Fallback:** Current Agents routes remain the fallback when the overlay runner is off or the graph cannot run. Worker dry-run stubs the hop before Coop.

### G2 — Negotiate Brief (later)

Behind `lindle.negotiate` after G1. Reads contract draft, counterparty history (from Lindle), and prior `review_comment` to produce negotiation term packs for `contract.pipeline.negotiate`. Default binding mode remains `fill` unless a later decision sets override.

### G3 — Risk & Compliance Options (later)

Behind MAS `negotiate.execute` / `vote`, or a fill overlay on a fleet that lacks MAS. Calls MAS HTTP routes (`crates/coop-registry/src/backends/mas.rs`) where needed.

---

## 6. Other Temporal HITL Touchpoints

| Workflow | Reasoning Hop | Temporal Gate | Signal(s) |
| --- | --- | --- | --- |
| `PrePilotAnalysis` | `prepilot.synthesize` (Lindle/MAS) | `prepilot.review` | `AnswerBatch`, `GateDecision` |
| `TenantOnboarding` | `onboarding.provision` (Lindle) | `onboard.review_tenant` | `GateDecision` |
| `ContractPipeline` | `contract.draft` / `contract.dpa` (G1 overlay on `agents-http`) | `human.review_drafts` | `GateDecision` |

---

## 7. Approver Identity (Human vs. Agent) & `GateDecision` Contract

**Every human or agent allowing/signaling a LangGraph HITL gate must have a verified Coop `Principal`** (`crates/coop-domain/src/auth.rs`, `crates/coop-store/src/auth.rs`):

| Caller Type | `Role` | Required `IdentityProof` / `AssuranceLevel` | Fleet & Actor Binding |
| --- | --- | --- | --- |
| **Human Approver** | `Role::Operator` (has `ACT` scopes including `Scope::FleetRunSignal`) | **OIDC / OAuth2 JWT** (`Medium`) or **mTLS** (`High`). `SharedSecret` (`Low`) is **rejected** in prod (`Scope::FleetRunSignal.min_assurance() == Medium`; dev only with `COOP_DEV_ASSURANCE_RELAX=1`). | Must be an active `FleetAgent` member of `{fleet_id}` (`coop:fleet:{id}:member:{agent_id}`), have a canonical `mapped_agent_id()`, and `body.actor == principal.agent_id`. |
| **Service / Automation Agent** | `Role::Service` (has `ACT` scopes including `Scope::FleetRunSignal`) | **mTLS** (`High`) or **OIDC/OAuth2** (`Medium`); `SharedSecret` only with `COOP_DEV_ASSURANCE_RELAX=1`. | Requires an explicit `fleet_ids` grant for `{fleet_id}` in `coop:auth:principal:{id}:fleet_grants` (`service_without_fleet_scope_denied` otherwise). May signal for a target `actor` in that fleet. |
| **Disallowed Roles** | `Role::Reader`, `Role::Contributor`, `Role::Admin` (without `Operator`/`Service`) | — | Denied (`Admin ≠ Act`: `Role::Admin` cannot execute `FleetRunSignal`). |

### Enforcement Checklist (`coop-a2a`)
1. **Active `Principal`**: Resolved by `IdentityAuth` (`PrincipalStatus::Active`; disabled/revoked credentials fail closed).
2. **Assurance & RBAC**: `Scope::FleetRunSignal` (`fleet:run.signal`) requires `AssuranceLevel::Medium` (`coop-domain` auth).
3. **Fleet & Actor Binding**: `require_fleet_op` + `bind_signal_actor` (`crates/coop-a2a/src/temporal_fleet.rs`) enforce `ensure_workflow_in_fleet`, active fleet membership (or scoped `Service` grant), and non-empty `mapped_agent_id()`.
4. **Audit**: Records `fleet.run.scope` and `fleet.run` events with `principal_id`, `agent_id`, `identity_revision`, and `fleet_revision`.

```bash
curl -sS -X POST "$COOP_URL/fleets/procurement/runs/$WORKFLOW_ID/signal" \
  -H "Authorization: Bearer $APPROVER_JWT_OR_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "signal": "GateDecision",
    "gate_id": "human.review_drafts",
    "actor": "approver-agent-id",
    "decision": "changes",
    "comment": "Align liability cap with prior MSA section 8.2"
  }'
```

- `decision`: `approve` | `reject` | `changes` (parsed by `parse_decision` in `crates/coop-a2a/src/temporal_fleet.rs`).
- `gate_id`: defaults by workflow (`human.review_drafts`, `prepilot.review`, `onboard.review_tenant`).

---

## 8. Verification Checklist (L1–L5)

- [x] **L1**: Overlay runner loads Redis graphs. `agents-http` `contract.draft` / `contract.dpa` run G1 in override mode, call native Agents templates, and fall back to Agents when the runner is off. Fill mode still forwards a native skill.
- [ ] **L2**: `contract.dpa` loads the prior MSA for the same `contractId` and surfaces mismatches in output.
- [ ] **L3**: `needs_clause_review` is a non-error hop payload. `ContractPipeline` still waits at `human.review_drafts`. `GateDecision(changes)` re-runs G1 with `review_comment`.
- [ ] **L4**: G2 (`lindle.negotiate`) and G3 (MAS `negotiate.execute` / `vote`) wired as overlays behind existing skills, without auto-attach.
- [ ] **L5**: `coop-temporal` still owns all durable waits, timers, and `GateDecision` phase gates. Overlay graphs stay one hop and do not sequence `contract.request` → `draft` → `dpa`.
