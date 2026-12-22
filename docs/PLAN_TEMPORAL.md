# Plan — Temporal for procurement sequence + human gates

**Parent (business operate + DDD / patterns):** [STRATEGY_PROCUREMENT.md](./STRATEGY_PROCUREMENT.md)  
**Status:** v1 scaffold in [`crates/coop-temporal/`](../crates/coop-temporal/) (Rust ContractPipeline draft)  
**Business journeys:** **2** — same as [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md); optional pre-pilot intake is planned separately  
**v1 scope:** **one workflow** — Contract pipeline (draft stage first)  
**TODO (checklist):** [TODO_TEMPORAL.md](./TODO_TEMPORAL.md)  
**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) (workstream index) · [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) · [PLAN_PREPILOT.md](./PLAN_PREPILOT.md) (intake before pilot) · [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) · [FLEET.md](./FLEET.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)  
**Sequence source of truth:** [`journey.rs`](../crates/coop-recipes/src/lib.rs)

## Why Temporal here

In-hub `procurement.sequence` is enough for demos. Production needs the **same two journeys**, durable:

- Multi-day waits on human gates without holding process memory
- Durable history of who approved which gate
- Retries when Lindle/MAS/Coop is briefly down
- Timers (remind, escalate, timeout)
- Clear split: **workflow** vs **agent brains** (LangGraph)

Temporal owns *when* hops and gates run. Coop stays auth + route.

**Rule:** Two Temporal workflows ↔ two TODO journeys. Contract pipeline stages (`draft` / `negotiate` / `close`) are **phases inside one workflow**, not three workflows.

**Reuse Coop — do not fork hop tables:** Temporal activities call existing Coop APIs:

- `GET /fleets/{fleetId}` — roster (speakers approve gates; systems include `procurement-orchestrator`)
- `message/send` → `procurement.sequence` + `on` — hop tables from [`journey.rs`](../crates/coop-recipes/src/lib.rs)

Temporal owns durable *when* (gates / retries); Coop owns *what* hops run.

## Two workflows (match TODO)

| # | Temporal workflow | TODO journey | `on` / stages |
|---|-------------------|--------------|---------------|
| 1 | **ContractPipeline** | Contract pipeline (Stage 02) | `draft` → `negotiate` → `close` (three stages, one run) |
| 2 | **CapabilityJourney** | Capability journey | `capability.journey` (one stage) |

```text
1. ContractPipeline   (Temporal workflow #1)
     draft      → request → draft → dpa → «human.review_drafts»
     negotiate  → negotiate.execute → lindle.negotiate → «human.approve_terms»
     close      → vote → vote → «human.legal_approval» → «human.signature»

2. CapabilityJourney  (Temporal workflow #2)
     capability.journey → discover → analyze → decide → negotiate → act → audit
```

Demos still call `procurement.sequence` with the same `on` values; Temporal does not invent a third choreography.

## v1 — ContractPipeline only (draft stage)

Ship **workflow #1**, and only the **draft** stage first. Negotiate/close phases and CapabilityJourney stay on the in-hub sequencer until draft + gate are proven.

```text
ContractPipeline (v1)
  draft → request → draft → dpa → «human.review_drafts»   ← Temporal
  negotiate / close                                       ← later, same workflow
CapabilityJourney                                         ← later (workflow #2)
```

**Done for v1 when:** draft hops run as Temporal activities, gate awaits a signal, worker restart mid-wait does not lose the run.

## Architecture

```text
┌─────────────┐  start(fleetId, …) ┌──────────────────┐
│ UI / webhook│ ─────────────────► │ Temporal worker  │
└─────────────┘                    │ (peer or sidecar)│
                                   └────────┬─────────┘
                        GET /fleets/{id}     │  resolve roster
                        message/send         │  activities = hops
                                            ▼
                                   ┌──────────────────┐
                                   │ coop-gateway     │
                                   │ AuthN/Z + fleets │
                                   └────────┬─────────┘
                           ┌────────────────┴────────────────┐
                           ▼                                 ▼
                     agents-http                            mas
                     (draft / later)                   (later stages)
```

**Do not** embed the Temporal SDK inside `coop-gateway`. Worker authenticates to Coop like any other principal (Service/Operator).

## Starting a fleet

| Step | What Temporal does |
|------|--------------------|
| 1 | Receive start: `{ fleetId, workflow: ContractPipeline\|CapabilityJourney, contractId?, data, … }` |
| 2 | `GET /fleets/{fleetId}` — require fleet exists |
| 3 | Bind: roster **membership** = gate ACL; `system` (and legacy `agent`) ids are members / invocable |
| 4 | Activities = Coop `message/send` (stage + `idempotencyKey`); gates = signals from fleet **members**; wait uses `pending_gate` + `GATE_TIMEOUT` |
| 5 | Workflow id: `proc:{fleetId}:contract:{runKey}` or `proc:{fleetId}:capability:{runKey}` |

```text
Temporal.start(ContractPipeline, fleetId="procurement", contractId="ctr:…", data={…})
  → Coop GET /fleets/procurement
  → draft activities → agents-http
  ← signal human.review_drafts
  → (v1 stop) later: continue negotiate → close in the same workflow
```

Fleet stays a **roster**; Temporal owns durable *when*. Counterparties A/B stay on **contract** payloads only ([FLEET.md](./FLEET.md)).

Suggested Coop peer skills (optional, after T3):

| Skill | Meaning |
|-------|---------|
| `fleet.start` | Start ContractPipeline or CapabilityJourney for `fleetId` + data |
| `fleet.signal` | Forward gate decision (actor must be a fleet `agent`) |
| `fleet.status` | Query workflow for fleet run |

---

## Workflow 1 — ContractPipeline

**Workflow id:** `proc:{fleetId}:contract:{runKey}`  
**Task queue:** `procurement`

One Temporal workflow; three stages matching TODO / `journey.rs` `next_event` chain.

```mermaid
stateDiagram-v2
  [*] --> Draft
  Draft --> AwaitReviewDrafts: hops ok
  AwaitReviewDrafts --> Negotiate: approve
  AwaitReviewDrafts --> Rejected: reject
  AwaitReviewDrafts --> Draft: changes
  Negotiate --> AwaitApproveTerms: hops ok
  AwaitApproveTerms --> Close: approve
  AwaitApproveTerms --> Rejected: reject
  Close --> AwaitLegal: votes ok
  AwaitLegal --> AwaitSignature: legal
  AwaitSignature --> Completed: signature
  AwaitReviewDrafts --> TimedOut: timer
  AwaitApproveTerms --> TimedOut: timer
  AwaitLegal --> TimedOut: timer
  AwaitSignature --> TimedOut: timer
```

### Stage: draft (`on: contract.pipeline.draft`) — **v1**

| Hop id | `target_agent` | Skill | Notes |
|--------|----------------|-------|-------|
| `1` | `agents-http` | `contract.request` | activity |
| `2` | `agents-http` | `contract.draft` | activity |
| `3` | `agents-http` | `contract.dpa` | activity |
| `4` | `human` | `human.review_drafts` | **gate** |

### ContractPipeline **input** (company-aware)

Start payload is [`ContractPipelineInput`](../crates/coop-temporal/src/domain.rs). The highlighted company surface is **`package`** (`DraftPackage`); identity selects the pilot.

| Field | Role |
|-------|------|
| `fleet_id` | Roster + workflow id (`proc:{fleetId}:contract:{runKey}`) |
| `company` | Pilot key for package defaults (defaults to `fleet_id`) |
| `tenant_id` / `contract_id` | Lindle isolation + deal id |
| **`package`** | Counterparties, purpose, volume, categories + `extra` map for company-specific keys |
| `data` | Optional raw overrides merged on top of `package` |

```json
{
  "fleet_id": "procurement",
  "run_key": "ctr:demo-1",
  "company": "procurement",
  "tenant_id": "tenant-a",
  "contract_id": "ctr:demo-1",
  "package": {
    "record_count": 50000,
    "data_bytes": 12000000,
    "data_categories": ["commercial", "contact"],
    "counterparty_a": "BuyerCo",
    "counterparty_b": "VendorCo",
    "purpose": "Pilot spend analytics"
  }
}
```

`DraftPackage::for_company(company)` supplies defaults per pilot; put company-only fields in `package` extras (flattened) without forking the workflow. Hop body after `stage_data()` uses camelCase (`counterpartyA`, …) for Lindle.

CLI: `coop-temporal-start --fleet-id … --company …` (required).

v1: on approve, workflow may complete or pause with `next` recorded — **do not implement negotiate/close activities yet**. Same workflow type gains those stages later.

### Stage: negotiate (`on: contract.pipeline.negotiate`) — later

| Hop id | `target_agent` | Skill | Notes |
|--------|----------------|-------|-------|
| `1` | `mas` | `negotiate.execute` | activity |
| `2` | `agents-http` | `lindle.negotiate` | activity |
| `3` | `human` | `human.approve_terms` | **gate** |

### Stage: close (`on: contract.pipeline.close`) — later

| Hop id | `target_agent` | Skill | Notes |
|--------|----------------|-------|-------|
| `1` | `mas` | `vote` | risk |
| `2` | `mas` | `vote` | compliance |
| `3` | `human` | `human.legal_approval` | **gate** |
| `4` | `human` | `human.signature` | **gate** → complete |

---

## Workflow 2 — CapabilityJourney (later)

**Workflow id:** `proc:{fleetId}:capability:{runKey}`

Same hop table as TODO / `capability.journey`:

| Hop id | `target_agent` | Skill |
|--------|----------------|-------|
| `0.pull.*` / `0.push.ocds` | `mcp-lindle` / `pipeworx` | MCP pull→push (same recipe; not a third workflow) |
| `1.discover` | `exa` | `web_search_exa` |
| `2.analyze.investigate` | `agents-http` | `investigate.execute` |
| `2.analyze.correlate` | `agents-http` | `correlate.execute` |
| `2.analyze.finance` | `mas` | `finance.read` |
| `3.decide` | `mas` | `vote` |
| `4.negotiate.mas` | `mas` | `negotiate.execute` |
| `4.negotiate.lindle` | `agents-http` | `lindle.negotiate` |
| `5.act.contract_request` | `agents-http` | `contract.request` |
| `6.audit.runs` | `agents-http` | `runs.read` |

After act, production may **start ContractPipeline** (workflow #1) for the same fleet — still only two workflow types.

---

## Human gates

Gate skills match `journey.rs`:

| Gate skill | Workflow / stage | In v1? |
|------------|------------------|--------|
| `human.review_drafts` | ContractPipeline / draft | **yes** |
| `human.approve_terms` | ContractPipeline / negotiate | later |
| `human.legal_approval` | ContractPipeline / close | later |
| `human.signature` | ContractPipeline / close | later |

Signal: `GateDecision` `{ gateId, decision: approve\|reject\|changes, actor, comment? }`.

**Rules:** await signal (no polling Coop); `reject` → Rejected; `changes` on review → re-run draft hops; `approve` advances stage (v1: end or record next).

### Timer (v1)

| Gate skill | Remind | Escalate | Timeout |
|------------|--------|----------|---------|
| `human.review_drafts` | 2d | 5d | 14d → `TimedOut` |

---

## Coop integration

### Auth

- Worker principal: Service role; v1 scopes = `contract.request`, `contract.draft`, `contract.dpa`
- Pass `tenant_id` through every activity body; never reuse speaker secrets inside Temporal

### Activity I/O sketch

```json
{
  "skill": "contract.draft",
  "target_agent": "agents-http",
  "tenantId": "demo-tenant",
  "contractId": "ctr:…",
  "recordCount": 50000,
  "dataBytes": 12000000,
  "dataCategories": ["commercial", "contact"],
  "counterpartyA": "BuyerCo",
  "counterpartyB": "VendorCo",
  "purpose": "Pilot spend analytics"
}
```

Activity result = Coop task artifact JSON (store `draftBody` / `contractId` / `draftPdfBase64` / `draftPdfUrl` in workflow state). Lindle Contract agent renders PDF; Coop/Temporal only pass it through.

## Implementation steps (v1)

| Step | Do | Done when |
|------|----|-----------|
| T1 | Docker compose: Temporal + UI + DB + worker; start **ContractPipeline** | ✅ `crates/coop-temporal/` (Rust) + dry-run |
| T2 | Draft-stage activities (hops 1–3) via Coop `/a2a` | Dry-run ✅; live Lindle still TODO |
| T3 | Gate `human.review_drafts`; reject / changes / approve | ✅ `GateDecision` signal; restart mid-wait TODO |
| T4 | Remind / escalate / timeout on that gate | Timeout → `TimedOut` |
| T5 | Optional `fleet.start` / `fleet.signal` / `fleet.status` | Hub can start without Temporal UI |

**Later:** negotiate + close phases in the **same** ContractPipeline workflow; then CapabilityJourney as workflow #2.

## Repo / layout

```text
crates/coop-temporal/          # Rust Temporal worker (workspace member)
  src/domain.rs                # DDD: Fleet, Gate Command, State, Strategy
  src/saga.rs                  # Saga / Template Method decisions
  src/ports.rs|adapters.rs     # Coop port + HTTP Adapter
  src/activities.rs|workflows.rs
  src/bin/worker.rs|start.rs|signal.rs
  Dockerfile                   # root docker-compose.yml runs the stack
```

Language: **Rust** (`temporalio-sdk`) — same workspace as Coop. CapabilityJourney comes later in the same crate.

## Docker

Sibling stack, not inside `coop-gateway` image:

| Service | Role |
|---------|------|
| `temporal` | Official server |
| `temporal-ui` | Web UI |
| `postgresql` | Persistence |
| `worker` | `coop-temporal-worker` → Coop `/a2a` |

```text
./scripts/up.sh
  temporal + ui + db + coop-gateway + coop-temporal-worker
  worker ──message/send──► coop-gateway (:7090)
```

## Non-goals (v1)

- No fourth/fifth Temporal workflow — only the two TODO journeys
- No separate Temporal workflow per `contract.pipeline.*` `on` event
- No Temporal inside `coop-gateway`
- No CapabilityJourney until ContractPipeline draft works
- No procurement domain types in Coop

## Done when (v1)

1. ContractPipeline draft run survives worker restart mid–`AwaitReviewDrafts`
2. Gate decisions appear in Temporal history
3. Demos still work with in-hub `procurement.sequence` + `dry_run`
4. Draft hop table matches `journey.rs` `contract_pipeline_draft()`
