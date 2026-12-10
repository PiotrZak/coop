# Plan — LangGraph for procurement hop reasoning

**Status:** not implemented  
**TODO (checklist):** [TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md)  
**Related:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) (workstream index) · [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)

## Why LangGraph here

Lindle `ContractGrain` already drafts MSA/DPA from a **data package** (records, bytes, categories, parties) via templates and volume bands. That is enough to prove Coop `contract.pipeline.draft` wiring.

LangGraph is for when templates are not enough:

- Clause wording that depends on several fields + prior MSA
- Consistency checks (DPA volumes must match MSA)
- Negotiate / risk options with branching (“large band → stronger security / liability”)
- Optional *clause-level* interrupt before the **phase** human gate (Temporal)

LangGraph owns *how* a hop thinks. **Temporal** (or in-hub orchestrator) owns *when* hops and phase gates run — see [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md).

## Architecture

```text
Temporal / procurement-orchestrator
        │  message/send  skill=contract.draft | contract.dpa | …
        ▼
   coop-gateway  (auth + route only)
        │
        ▼
   Lindle / MAS HTTP
        │
        ▼
   LangGraph graph  ←── tools: data package, templates, prior artifact
        │
        ▼
   same Coop skill response shape (draftBody, clauses, dataSummary)
```

**Do not** add LangGraph to `coop-gateway`. Graphs live behind existing Backend.Agents / MAS endpoints so Coop skill names stay stable.

## Graphs to build

### G1 — Contract draft (Lindle) — primary

Triggered by `POST /agents/contract/draft` and `/agents/contract/dpa` (Coop: `contract.draft`, `contract.dpa`).

```mermaid
flowchart TB
  IN[ingest_data_package] --> BAND[resolve_volume_band]
  BAND --> TPL[select_clause_templates]
  TPL --> LLM[draft_sections]
  LLM --> CHK{consistency_check}
  CHK -->|ok| OUT[emit_draftBody + clauses]
  CHK -->|fail| LLM
  OUT --> OPT{clause_interrupt?}
  OPT -->|yes| WAIT[interrupt — feedback in artifact]
  OPT -->|no| DONE[return to grain / HTTP]
  WAIT --> DONE
```

| Node | Input | Output |
|------|-------|--------|
| `ingest_data_package` | JSON from Coop/grain (`recordCount`, `dataBytes`, `dataCategories`, parties, purpose, …) | normalized state |
| `resolve_volume_band` | records/bytes | `small`…`xlarge` (same bands as today’s templates) |
| `select_clause_templates` | band + doc type msa\|dpa | clause skeletons |
| `draft_sections` | skeletons + state | prose sections |
| `consistency_check` | MSA state vs DPA draft | pass / fix list |
| `clause_interrupt` optional | draft | `status: needs_clause_review` + comments field |

**DPA graph** should load prior MSA artifact (`requestRef` / `contractId`) into state so categories and volumes cannot drift.

### G2 — Negotiate brief (Lindle) — secondary

Behind `lindle.negotiate`: talking points from insight + draft terms + volume band.

### G3 — Risk / compliance options (MAS) — secondary

Behind `negotiate.execute` / `vote`: branch on disputed clauses and band; return structured options (not free-form only).

## State (Contract graph)

Keep state small and JSON-serializable (grain or checkpointer):

```json
{
  "tenantId": "…",
  "contractId": "…",
  "documentType": "msa|dpa",
  "partyA": "…",
  "partyB": "…",
  "records": 50000,
  "bytes": 12000000,
  "categories": ["commercial", "contact"],
  "purpose": "…",
  "jurisdiction": "EU",
  "retention": "…",
  "volumeBand": "medium",
  "priorMsaContractId": null,
  "sections": [],
  "issues": [],
  "draftBody": null
}
```

Checkpointer: start with in-memory / grain-local; Postgres/SQLite later if interrupts span requests.

## Coop skill contract (unchanged names)

| Skill | Graph | Response must still include |
|-------|-------|-----------------------------|
| `contract.request` | none (store package) | `dataSummary`, `nextStep: draft` |
| `contract.draft` | G1 MSA | `documentType: msa`, `draftBody`, `clauses`, `dataSummary` |
| `contract.dpa` | G1 DPA | `documentType: dpa`, `draftBody`, `clauses`, link to MSA |
| `lindle.negotiate` | G2 | briefing JSON |
| `negotiate.execute` / `vote` | G3 | options / decision support |

Coop and Temporal should not need to know a graph ran — only richer artifacts.

## Phase gate vs graph interrupt

| Kind | Owner | Example |
|------|-------|---------|
| **Phase human gate** | Temporal / `procurement-orchestrator` | `review_drafts`, `legal`, `signature` |
| **Clause interrupt** | LangGraph (optional) | “Liability cap wording unclear” before returning hop |

Clause interrupt **feeds** the phase gate (surface issues in artifact); it does **not** replace Temporal waits.

## Implementation steps

| Step | Do | Done when |
|------|----|-----------|
| L1 | G1 behind `ContractGrain` draft/dpa: ingest → band → draft → check | Drafts beat pure templates on a fixed eval set |
| L2 | DPA state loads MSA; volumes/categories must match | Mismatch → `issues[]` or failed check |
| L3 | Optional clause interrupt; artifact flag for UI | Hop returns `needs_clause_review` without breaking Coop |
| L4 | G2/G3 for negotiate + risk/compliance | Structured options on `lindle.negotiate` / MAS skills |
| L5 | No Coop code changes except docs; Temporal still owns phase gates | `coop-gateway` has zero LangGraph deps |

## Suggested placement (Lindle)

```text
Backend.Agents/
  …/ContractGrain.cs          # calls IContractDraftGraph (templates today, LangGraph later)
  …/ContractDraft/            # or Python sidecar if graph is Python-first
       templates.py|cs        # current band logic (keep as tool)
       graph.py               # LangGraph definition
```

Prefer: **grain stays thin**; graph is a port (`IContractDraftGraph`) so templates remain the fallback if the graph is down.

## Non-goals

- No LangGraph in Coop crates
- No replacing Temporal for multi-day gates
- No new Coop skills (`contract.draft.v2` etc.) — evolve payload only
- No writing to customer CLM in v1 (Zero-Friction read-only pilot)

## Done when

1. Same Coop skills return MSA/DPA with `draftBody` that references real input volumes/categories
2. DPA rejects or flags inconsistent MSA linkage
3. Turning the graph off falls back to today’s templates without Coop changes
4. Phase gates still enforced only by Temporal / orchestrator
