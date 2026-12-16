# Plan — PrePilot → Tenant Onboarding (Pilot Flow −1 → 0)

**Status:** implementing on `feat/prepilot-tenant-onboarding` — L1–L3, C1–C4 in progress (MVP scope locked)  
**Ops spine:** Lindle Obsidian `01 Initiatives/Lindle/Ops/Pilot Flow.md` · [CUSTOMER_ONBOARDING.md](../../Lindle/docs/business/CUSTOMER_ONBOARDING.md)  
**Related:** [PLAN_PREPILOT.md](./PLAN_PREPILOT.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [TODO_TEMPORAL.md](./TODO_TEMPORAL.md) · Lindle [PLAN_PREPILOT.md](../../Lindle/docs/plan(todo)/PLAN_PREPILOT.md)

Automates Pilot Flow **−1 Pre-pilot** and **0 Kickoff** (tenant + demo graph from answers). **−1a free 3-day** starts `TenantOnboarding` alone with a fixture/partial pack.

```text
PrePilotAnalysis  →  TenantOnboarding  →  CapabilityJourney  →  ContractPipeline
  (−1 intake)          (0 tenant+mock)      (PLAN_TEMPORAL)        (PLAN_TEMPORAL)
         └─ child workflow (Temporal) ─┘
```

---

## Locked decisions (MVP)

| # | Decision | Choice |
|---|----------|--------|
| 1 | Workflow shape | **Two** workflows: `PrePilotAnalysis` + `TenantOnboarding`. Connect with Temporal **child workflow**: parent starts child on conclusion **approve**. Either workflow also startable alone via Coop. |
| 2 | Scope | **Full MVP** for −1→0 (skills, both workflows, Coop start/signal, seed tiers, docs) |
| 3 | Neo4j path | **Simple:** Orleans `OnboardingGrain` calls Lindle FastAPI (create tenant + seed). Reuse Python Neo4j writers; no C# graph seeder. |
| 4 | Seed depth | **Small packs**, selected by **`seed_tier`**: `lite` \| `standard` (default) \| `full` (reserved; not required for MVP) |
| 5 | How runs start | **Coop** starts Temporal (T5-style `fleet.start` / workflow start API + signal). CLI optional for local smoke only. |
| 6 | Docs | This file + Pilot Flow + CUSTOMER_ONBOARDING + PLAN_PREPILOT stay in sync |

### Temporal child workflow

Temporal supports **ExecuteChildWorkflow**: `PrePilotAnalysis` awaits `prepilot.review_conclusion` approve, then starts `TenantOnboarding` as a **child** (same or derived `run_key`, pass opaque `answer_pack`, `company`, `seed_tier`). Parent can wait for child result or detach (`PARENT_CLOSE_POLICY` / async) — MVP: **await child** so −1→0 is one operator-visible chain; child history remains its own workflow id for signals on `onboard.review_tenant`.

Standalone: Coop `fleet.start` with workflow type `TenantOnboarding` (−1a / re-provision).

---

## Split

| Lives in **Coop** | Lives in **Lindle** |
|-------------------|---------------------|
| Temporal both workflows + child handoff | Question bank A1–A6 / B1–B8 |
| Gates, timers, fleet ACL | Answer pack + synthesize persist |
| `/a2a` activities → skills | Orleans grains (prepilot + onboard) |
| `fleet.start` / `fleet.signal` / `fleet.status` | FastAPI: create tenant + tiered seed |
| Opaque JSON only | Fit brief + demo graph content |

---

## Ops map

| Ops phase | Temporal | Lindle | Outcome |
|-----------|----------|--------|---------|
| **−1a Free 3-day** | Coop starts `TenantOnboarding` (fixture pack, `seed_tier: lite`) | `onboarding.provision` → FastAPI seed | Demo tenant; feel product |
| **−1 Pre-pilot** | Coop starts `PrePilotAnalysis` | `prepilot.ask` / `synthesize` | Answer pack + go/no-go brief |
| **0 Kickoff** | Child (or alone) `TenantOnboarding` | Tenant + tiered mock graph | Workspace; insights on demo data |
| **1+ Access** | Unchanged | Real CSV/connectors | Augment/replace demo |

Seeded nodes: `data_confidence: "demo"`.

---

## Question bank (answer-pack contract)

SoT wording: Lindle `docs/plan(todo)/PLAN_PREPILOT.md`. Pack keys: `A1`–`A6`, `B1`–`B8`, plus `company`, optional `region` / `company_size` / `sector`.

### A — Report

| Id | Question | Use |
|----|----------|-----|
| A1 | Which pain points are common across markets, and which depend on regulation, supplier structure, digital maturity, or sector? | Scenario flags inside tier |
| A2 | In which regions and company sizes is supplier-data quality perceived as an urgent problem? | Geography + scale knobs |
| A3 | Which ERP, P2P, CLM, and supplier-management systems appear among the ICPs Lindle intends to serve? | `source_system` tags |
| A4 | Who experiences the pain, who uses the solution, who influences the purchase, and who approves the budget in each target market? | Role stubs |
| A5 | What differences exist between priorities stated by Procurement professionals and priorities perceived by Finance, IT, and leadership? | Priority notes |
| A6 | What concrete evidence would demonstrate that Lindle’s intelligence saves time, reduces risk, or improves a decision? | Proof on `:Tenant` |

### B — Interview

| Id | Question | Use |
|----|----------|-----|
| B1 | Tell me about the last time you lacked information to make a purchasing decision. | Storyline |
| B2 | How did you find and verify that information? | Search-path labels |
| B3 | Which spreadsheets, systems, and people did you need to consult? | Artifact labels |
| B4 | How long did it take, and what happened because of the delay? | Timing skew |
| B5 | What happens when someone does not use the official system? | Off-contract scenario (if tier allows) |
| B6 | Which tool was implemented and later stopped being used? Why? | Metadata |
| B7 | Who notices the problem, who chooses the solution, and who approves the budget? | Reinforce A4 |
| B8 | What would need to improve to justify a paid pilot? | Pilot bar (≥ €2,500 Ops floor) |

Fixture: `prepilot_acme.json` → tenant `acme`.

---

## Seed tiers (small packs)

Configurable via `seed_tier` on `TenantOnboarding` input / `onboarding.provision` body. Answers tweak labels/scale inside the chosen pack — they do **not** expand tier size.

| Tier | Graph (approx) | Scenarios | When |
|------|----------------|-----------|------|
| **`lite`** | ~10 suppliers / 8 contracts / 28 invoices + **1** pilot user | One sharp tension (e.g. renewal **or** leakage) | −1a 3-day default |
| **`standard`** (MVP default) | ~20 / 16 / 60 + **2** pilot users (or Lindle `_seed` plan) | Renewal + leakage + concentration | Kickoff after PrePilot |
| **`full`** | ~30 / 24 / 90 + **3** pilot users | Broader INS coverage | Post-MVP; not required |

Pilot users come from CUSTOMER_ONBOARDING §4.2 (procurement lead → executive sponsor → IT/InfoSec), labeled from answer-pack **A4/B7** when present. Deterministic ids `{tenant_id}_pilot_{seat}`; emails `{seat}@{tenant_id}.pilot.lindle.dev` (public TLD — `/auth/login` rejects `.local`); demo password `ONBOARD_DEMO_PASSWORD` (default `PilotDemo123!`). Shared helpers live in Lindle `pilot_seats.py` (seed + pack UI must stay in sync).

Prefix: `{tenantId}_onboard_*`. Idempotent MERGE.

---

## Architecture

```text
Operator / UI
   │  Coop fleet.start / fleet / status
   ▼
Coop gateway ──► Temporal Cloud (worker: coop-temporal)
                     │
         PrePilotAnalysis ──child──► TenantOnboarding
                     │                      │
                     ▼                      ▼
              /a2a prepilot.*        /a2a onboarding.provision
                     │                      │
                     ▼                      ▼
              Lindle Orleans          OnboardingGrain
                                           │
                                           ▼
                                    FastAPI admin/seed
                                           │
                                           ▼
                                         Neo4j
```

```mermaid
stateDiagram-v2
  [*] --> PrePilotBrief
  PrePilotBrief --> AskReport
  AskReport --> CollectReport
  CollectReport --> AskInterview
  AskInterview --> CollectInterview
  CollectInterview --> Synthesize
  Synthesize --> ReviewConclusion
  ReviewConclusion --> StartChildOnboard: approve
  ReviewConclusion --> Synthesize: changes
  ReviewConclusion --> Rejected: reject
  StartChildOnboard --> ProvisionTenant
  ProvisionTenant --> ReviewTenant
  ReviewTenant --> Ready: approve
  ReviewTenant --> ProvisionTenant: changes
  ReviewTenant --> Rejected: reject
  CollectReport --> TimedOut
  CollectInterview --> TimedOut
```

---

## Workflows

### 1. PrePilotAnalysis

| | |
|--|--|
| **Id** | `proc:{fleetId}:prepilot:{runKey}` |
| **Queue** | `procurement` |
| **Skills** | `prepilot.ask`, `prepilot.synthesize` |
| **Gates** | `prepilot.collect_report` · `prepilot.collect_interview` · `prepilot.review_conclusion` |
| **Timers** | Collect 2d / 5d / 14d · Review 1d / 3d / 7d |
| **On approve** | **ExecuteChildWorkflow** `TenantOnboarding` with `answer_pack`, `company`, `seed_tier` (default `standard`) |

### 2. TenantOnboarding

| | |
|--|--|
| **Id** | `proc:{fleetId}:onboard:{runKey}` |
| **Queue** | `procurement` |
| **Skills** | `onboarding.provision`, `onboarding.status` |
| **Gate** | `onboard.review_tenant` (~7d) |
| **Result** | `{ tenant_id, seed_tier, seed_summary, status }` |

Input sketch:

```json
{
  "fleet_id": "procurement",
  "run_key": "onboard:acme-2026-q1",
  "company": "Acme",
  "tenant_id": "acme",
  "seed_tier": "standard",
  "answer_pack": { "A1": {}, "B8": {} }
}
```

---

## Coop start / signal (MVP)

Promote [TODO_TEMPORAL.md](./TODO_TEMPORAL.md) **T5** into MVP for these workflows:

| Skill / route | Job |
|---------------|-----|
| `fleet.start` | Start `PrePilotAnalysis` **or** `TenantOnboarding` by type + input |
| `fleet.signal` | Forward gate signals (`AnswerBatch`, `GateDecision`) |
| `fleet.status` | Workflow describe / result sketch |

Worker remains outside gateway; gateway holds Temporal client for start/signal only (or thin sidecar) — same non-goal: **no Temporal SDK inside hop logic**; start/signal is fine at the edge.

---

## Lindle

### Orleans HTTP

| Method | Path | Skill |
|--------|------|-------|
| `POST` | `/agents/prepilot/ask` | `prepilot.ask` |
| `POST` | `/agents/prepilot/synthesize` | `prepilot.synthesize` |
| `POST` | `/agents/onboard` | `onboarding.provision` |
| `GET` | `/agents/onboard/{tenantId}` | `onboarding.status` |

### FastAPI (called by OnboardingGrain)

Simplest reuse of existing Neo4j stack:

- Ensure tenant exists (`POST /admin/tenants` or internal equivalent with service auth)
- `POST /internal/onboard/seed` (or admin) body: `{ tenant_id, seed_tier, answer_pack }` → MERGE demo graph for that tier

Grain: validate → call FastAPI → return summary. No Cypher in C# for MVP.

---

## Coop routes

`crates/coop-application/src/backends/lindle.rs`:

- `prepilot.ask` → `POST /agents/prepilot/ask`
- `prepilot.synthesize` → `POST /agents/prepilot/synthesize`
- `onboarding.provision` → `POST /agents/onboard`
- `onboarding.status` → `GET /agents/onboard/{tenantId}`

---

## MVP implementation order

| Step | Where | Do |
|------|-------|----|
| L1 | Lindle | Question bank + `prepilot.ask` + Acme fixture |
| L2 | Lindle | `prepilot.synthesize` + persist |
| L3 | Lindle | FastAPI tiered seed (`lite`/`standard`) + `OnboardingGrain` → FastAPI |
| C1 | Coop | Skill routes |
| C2 | Coop | `TenantOnboarding` workflow + activities |
| C3 | Coop | `PrePilotAnalysis` + **child** start of TenantOnboarding |
| C4 | Coop | `fleet.start` / `fleet.signal` / `fleet.status` for both types |
| D1 | Docs/Ops | This file · Pilot Flow · CUSTOMER_ONBOARDING · PLAN_PREPILOT |

---

## Non-goals

- Questionnaire types in Coop domain  
- Temporal SDK inside sequence/hop logic  
- Real connector ingest (Phase 1)  
- `full` seed tier implementation in MVP  
- Replacing CapabilityJourney / ContractPipeline  

---

## Done when (MVP)

- Coop `fleet.start` PrePilotAnalysis → collect → approve → **child** TenantOnboarding provisions `standard` demo tenant  
- Coop `fleet.start` TenantOnboarding alone with `lite` + fixture works for −1a  
- Re-seed same tenant+tier is idempotent; gates survive worker restart  
- Ops docs describe the same −1→0 chain  
