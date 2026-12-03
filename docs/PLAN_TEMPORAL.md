# Plan — Temporal for procurement sequence + human gates

**Status:** not implemented  
**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) · [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) · [FLEET.md](./FLEET.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)

## Why Temporal here

In-hub `procurement.sequence` is enough for demos (`dry_run`, short sequences after each gate). Production Flow 2 needs:

- Multi-day waits (legal / signature) without holding process memory
- Durable history of who approved which gate
- Retries when Lindle/MAS/Coop is briefly down
- Timers (remind, escalate, timeout)
- Clear split: **workflow** vs **agent brains** (LangGraph)

Temporal owns *when* hops and gates run. Coop stays auth + route. LangGraph (if any) runs inside hop backends — see [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md).

## Architecture

```text
┌─────────────┐  start(fleetId, …) ┌──────────────────┐
│ UI / webhook│ ─────────────────► │ Temporal worker  │
└─────────────┘                    │ (peer or sidecar)│
                                   └────────┬─────────┘
                        GET /fleets/{id}     │  resolve roster
                        message/send        │  activities
                                            ▼
                                   ┌──────────────────┐
                                   │ coop-gateway     │
                                   │ AuthN/Z + fleets │
                                   └────────┬─────────┘
                           ┌────────────────┼────────────────┐
                           ▼                ▼                ▼
                    agents-http           mas      (fleet system agents)
```

**Do not** embed the Temporal SDK inside `coop-gateway`. Worker authenticates to Coop like any other principal (Service/Operator).

## Starting a fleet

Temporal is the **starter** of a fleet run: it loads the fleet roster from Coop, then drives Flow 2 (and later Flow 1) by calling system agents; speaking agents (`role: agent`) are the principals that approve gates.

| Step | What Temporal does |
|------|--------------------|
| 1 | Receive start: `{ fleetId, contractId, dataPackage, … }` |
| 2 | `GET /fleets/{fleetId}` (or cached `COOP_FLEETS_JSON`) — require fleet exists |
| 3 | Bind workflow: speakers = `role: agent`, tools = `role: system` (`agents-http`, `mas`, …) |
| 4 | Run activities as Coop `message/send` to **system** targets; gate signals attributed to **agent** members |
| 5 | Workflow id includes fleet: `proc:{fleetId}:{contractId}` |

```text
Temporal.start(fleetId="procurement", contractId="ctr:…")
  → Coop GET /fleets/procurement
  → activities → agents-http / mas / procurement.sequence
  ← signals from agent-a / agent-b (fleet agents) at human gates
```

Fleet stays a **roster**; Temporal owns durable *when*. Counterparties A/B stay on **contract** payloads only ([FLEET.md](./FLEET.md)).

Suggested Coop peer skills (optional):

| Skill | Meaning |
|-------|---------|
| `fleet.start` | Start Temporal workflow for `fleetId` + contract/data |
| `fleet.signal` | Forward gate decision (actor must be a fleet `agent`) |
| `fleet.status` | Query workflow for fleet run |

## Workflow shape

**Workflow id:** `proc:{fleetId}:{contractId}`  
**Task queue:** `procurement` (or env-configurable)

### Phases (map to Coop Flow 2a / 2b)

```mermaid
stateDiagram-v2
  [*] --> Drafting
  Drafting --> AwaitReviewDrafts: MSA+DPA ok
  AwaitReviewDrafts --> Negotiating: signal review_drafts approved
  AwaitReviewDrafts --> Rejected: signal rejected
  Negotiating --> AwaitApproveTerms: negotiate hops ok
  AwaitApproveTerms --> RiskCompliance: signal approve_terms
  RiskCompliance --> AwaitLegal: vote hops ok
  AwaitLegal --> AwaitSignature: signal legal
  AwaitSignature --> Completed: signal signature
  AwaitReviewDrafts --> TimedOut: timer
  AwaitApproveTerms --> TimedOut: timer
  AwaitLegal --> TimedOut: timer
  AwaitSignature --> TimedOut: timer
```

| Phase | Activities (Coop skills) | Then |
|-------|--------------------------|------|
| Drafting | `contract.request` → `contract.draft` → `contract.dpa` | await `review_drafts` |
| Negotiating | `negotiate.execute` → `lindle.negotiate` | await `approve_terms` |
| RiskCompliance | `vote` (risk) → `vote` (compliance) | await `legal` |
| Closing | (optional persist / `feedback.execute`) | await `signature` → complete |

Prefer **one skill per activity** so retries and gate boundaries stay clear. Demos may use in-hub `procurement.sequence` with the Flow 2a/2b JSON from [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md).

## Human gates

| Gate id | After | Signal name | Payload (min) |
|---------|-------|-------------|-----------------|
| `review_drafts` | MSA + DPA | `GateDecision` | `{ gateId, decision: approve\|reject\|changes, actor, comment? }` |
| `approve_terms` | negotiate | same | same + optional amended terms ref |
| `legal` | risk + compliance | same | same |
| `signature` | legal | same | same + external e-sign id optional |

**Rules:**

- Workflow uses `Workflow.await` / signal (or Update) — no polling Coop
- Reject → workflow fails or enters `ChangesRequested` (re-run draft activities)
- `changes` on `review_drafts` → back to Drafting with comment in next activity input

### Timers (defaults — tune later)

| Gate | Remind | Escalate | Timeout |
|------|--------|----------|---------|
| `review_drafts` | 2d | 5d (notify Operator) | 14d → `TimedOut` |
| `approve_terms` | 1d | 3d | 7d |
| `legal` | 3d | 7d | 21d |
| `signature` | 2d | 5d | 14d |

Escalate activity: Coop `message/send` with skill `vote` or a notify peer — keep opaque.

## Coop integration

### Auth

- Worker principal: Service role, scopes for `contract.*`, `lindle.negotiate`, `negotiate.execute`, `vote`, `feedback.execute`
- Pass `tenant_id` through every activity body; never reuse speaker secrets inside Temporal

### Optional peer on Coop

Register `temporal-procurement` via `COOP_PEERS_JSON` **or** LocalOrchestrator-style thin adapter later:

| Skill | Meaning |
|-------|---------|
| `fleet.start` | Start workflow for fleet + data package |
| `fleet.signal` | Forward `GateDecision` (fleet agent actor) |
| `fleet.status` | Query workflow status / pending gate |

Until that peer exists, start/signal via Temporal CLI/UI or a small HTTP sidecar.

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

Activity result = Coop task artifact JSON (store `draftBody` / `contractId` in workflow state for later hops).

## Implementation steps

| Step | Do | Done when |
|------|----|-----------|
| T1 | Worker + Temporal SDK; start takes `fleetId`; id `proc:{fleetId}:{contractId}` | Can start from fleet roster |
| T2 | Load fleet from Coop; activities → **system** members; one skill per activity | Drafting completes against Lindle |
| T3 | Gate signals from **agent** members; reject / changes | Approve moves phase; reject in history |
| T4 | Remind / escalate / timeout timers | Timeout → `TimedOut` with audit |
| T5 | Optional Coop skills `fleet.start` / `fleet.signal` / `fleet.status` | Hub can start a fleet run without Temporal UI |
| T6 | Production Flow 2 = Temporal + fleet; in-hub `procurement.sequence` for demos | Durable Stage 02 live |

## Repo / layout (suggested)

```text
(temporal-procurement)/   # new small service OR Lindle sibling — not inside coop crates
  workflows/procurement_flow2.py|ts
  activities/coop_a2a.py|ts
  worker.py|ts
coop/                     # unchanged except optional peer config docs
```

Language: TypeScript or Python both fine; match whatever the team already runs for workers.

## Non-goals

- No Temporal inside `coop-domain` / `coop-gateway`
- No procurement domain types in Coop (still opaque skills + JSON)
- No replacing LangGraph — Temporal does not draft clauses
- No auto e-sign integration in v1 (signature gate = human signal only)

## Done when

1. One pilot contract survives worker restart mid–`AwaitLegal`
2. Gate decisions appear in Temporal history and optional Coop/Langfuse hop logs
3. Demo path still works with in-hub `procurement.sequence` + `dry_run` without Temporal
