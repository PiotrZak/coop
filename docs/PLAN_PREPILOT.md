# Plan — PrePilotAnalysis (Temporal in Coop)

**Status:** planned (not implemented)  
**Workflow:** **PrePilotAnalysis** — durable ask → collect → review  
**Domain owner:** Lindle — [Lindle PLAN_PREPILOT.md](../../Lindle/docs/plan(todo)/PLAN_PREPILOT.md) (questions, answers, Lindle-fit conclusion)  
**Related:** [PLAN_ONBOARDING.md](./PLAN_ONBOARDING.md) (−1→0 spine) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [ARCHITECTURE.md](./ARCHITECTURE.md) · [PROCUREMENT_PROCESS.md](./PROCUREMENT_PROCESS.md)

## Split

| Lives in **Coop** (`coop-temporal`) | Lives in **Lindle** |
|-------------------------------------|---------------------|
| Temporal workflow + gates + timers | Question bank A/B |
| Fleet roster / who may answer | Answer pack + persist |
| Activities = Coop `/a2a` to skills | `prepilot.ask` / `prepilot.synthesize` |
| Workflow id / task queue | Lindle-fit conclusion content |

Procurement Temporal workflows stay in Coop next to ContractPipeline / CapabilityJourney. Coop does **not** own questionnaire or fit-report models — opaque skill I/O only.

```text
PrePilotAnalysis  →  TenantOnboarding  →  CapabilityJourney  →  ContractPipeline
  (this doc)         (PLAN_ONBOARDING)    (PLAN_TEMPORAL)       (PLAN_TEMPORAL)
```

**Handoff (MVP):** on `prepilot.review_conclusion` **approve**, start **TenantOnboarding** as a Temporal **child workflow** (opaque `answer_pack`, `seed_tier` default `standard`). Standalone onboard (−1a) via Coop `fleet.start`. Full spine, tiers, FastAPI seed path: [PLAN_ONBOARDING.md](./PLAN_ONBOARDING.md).

---

## Architecture

Same pattern as [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md): worker outside `coop-gateway`.

```text
Operator ──start──► Temporal PrePilotAnalysis (Coop worker)
                         │
               ask / remind / await answers
                         │
               Coop /a2a ──► agents-http (Lindle prepilot.*)
                          └► mas (optional assist)
                         │
               signal AnswerBatch → synthesize → review gate
```

**Workflow id:** `proc:{fleetId}:prepilot:{runKey}`  
**Task queue:** `procurement` (or `prepilot`)

### Start input (sketch)

```json
{
  "fleet_id": "procurement",
  "run_key": "prepilot:acme-2026-q1",
  "company": "Acme",
  "region": "DACH",
  "company_size": "mid-market",
  "sector": "manufacturing",
  "stakeholders": [
    { "id": "proc-lead", "role": "procurement", "actor": "agent-a" },
    { "id": "cfo", "role": "finance", "actor": "agent-b" }
  ],
  "question_sets": ["report", "interview"]
}
```

---

## Phases (Temporal)

```mermaid
stateDiagram-v2
  [*] --> Brief
  Brief --> AskReport: package ready
  AskReport --> CollectReport: questions issued
  CollectReport --> AskInterview: report answers in
  AskInterview --> CollectInterview: questions issued
  CollectInterview --> Synthesize: interview answers in
  Synthesize --> AwaitReview: draft conclusion
  AwaitReview --> Completed: approve
  AwaitReview --> Synthesize: changes
  AwaitReview --> Rejected: reject
  CollectReport --> TimedOut: timer
  CollectInterview --> TimedOut: timer
```

| Phase | Temporal | Calls |
|-------|----------|-------|
| Brief | activities | `GET /fleets/{id}` |
| Ask report / interview | activities | Lindle `prepilot.ask` |
| Collect | **gates** + remind | signals with opaque `answers` |
| Synthesize | activities | Lindle `prepilot.synthesize` (+ MAS) |
| Review | **gate** | `approve` / `reject` / `changes` |

Gates: `prepilot.collect_report` · `prepilot.collect_interview` · `prepilot.review_conclusion`.

### Timers (default)

| Gate | Remind | Escalate | Timeout |
|------|--------|----------|---------|
| Collect report | 2d | 5d | 14d |
| Collect interview | 2d | 5d | 14d |
| Review conclusion | 1d | 3d | 7d |

---

## Implementation (Coop)

| Step | Do | Done when |
|------|----|-----------|
| P0 | Workflow next to ContractPipeline; Coop `fleet.start` / signal | `proc:…:prepilot:…` starts |
| P1 | Ask → Collect → Ask → Collect | Signals fill opaque answer pack |
| P2 | Synthesize activity via Coop → Lindle | Conclusion artifact returned |
| P3 | Review gate + timers | Approve completes; timeout → `TimedOut` |
| P4 | Child `TenantOnboarding` on approve | −1→0 chain in one Temporal parent/child |

**Order:** ship with [PLAN_ONBOARDING.md](./PLAN_ONBOARDING.md) MVP (TenantOnboarding + child handoff); before CapabilityJourney.

## Non-goals

- No question/conclusion types in Coop domain  
- No Temporal SDK inside `coop-gateway`  
- Not a third *deal* journey — intake only; see Lindle doc for product meaning  
