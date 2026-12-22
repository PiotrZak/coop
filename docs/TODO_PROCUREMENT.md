# TODO — Coop × procurement architecture

**Parent (business operate):** [STRATEGY_PROCUREMENT.md](./STRATEGY_PROCUREMENT.md)  
Intent / session notes. Spine: [ARCHITECTURE.md](./ARCHITECTURE.md).  
Broader cycle / pain points: [PROCUREMENT_PROCESS.md](./PROCUREMENT_PROCESS.md).  
Pre-pilot intake (Temporal): [PLAN_PREPILOT.md](./PLAN_PREPILOT.md).  
Orchestrator / journeys / MCP honesty (single source of truth): [PLAN_ORCHESTRATOR_TOOLS.md](./PLAN_ORCHESTRATOR_TOOLS.md).  
No RFQ/INS payloads in Coop; Fleet is roster only; contract counterparties stay in Lindle.

## How it fits Coop

| Piece | Role |
|-------|------|
| Hub | Auth + route `/a2a` |
| Fleet `procurement` | Who speaks (`agent`) vs who is called (`system`) |
| `procurement.sequence` | Demo multi-hop via domain events (`on`) |
| Journeys | Capability journey + contract pipeline ([`journey.rs`](../crates/coop-recipes/src/lib.rs)) |
| Temporal | Starts fleet runs + durable gates ([PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md)) |

**Register adapters + identity + fleet → then `on` event (or Temporal.start).**

## Main use case — fully automate the Lindle Enterprise Pilot

**Source of truth (Lindle):** [`CUSTOMER_ONBOARDING.md`](../../Lindle/docs/business/CUSTOMER_ONBOARDING.md) §3–5 · [`PROSPECT_OVERVIEW.md`](../../Lindle/docs/business/PROSPECT_OVERVIEW.md) §6–7.

**Pilot goal:** first **~$100k documented “found money”** within **~30 days**, Zero-Friction: **no re-upload**, **read-only** sources, **tenant isolation**.

**Coop’s job:** A2A auth hub that brokers every pilot hop — Lindle for tenant/insights/contracts/persist, MAS for debate/negotiate/risk/compliance assist.

```mermaid
flowchart TB
  subgraph pilot [Lindle Enterprise Pilot — automate via Coop]
    P0[0 Kickoff]
    P1[1 Access and connect]
    P2[2 First signals]
    P3[3 Deepening]
    P4[4 Executive readout]
    P5[5 Conversion optional]
  end
  P0 --> P1 --> P2 --> P3 --> P4 --> P5
  P2 -. contract action loop .-> CF[contract.pipeline]
  CF --> P3
```

| Pilot phase | Automate via Coop |
|-------------|-------------------|
| **0 Kickoff** | Orchestrator → principals; optional `tenant_profile.read` |
| **1 Access & connect** | Ingest confirmations as A2A tasks (Lindle owns connectors) |
| **2 First signals** | `capability.journey` (investigate / correlate / vote / …) |
| **3 Deepening** | `contract.pipeline.*` + `lindle.negotiate` / `portfolio.optimize` / `feedback.execute` |
| **4 Executive readout** | MAS `raport.consult` + Lindle persist artifact |
| **5 Conversion** | Same hub; promote scopes |

---

## Coop agent registry (existing backends)

Two adapters. Skills are opaque strings; no domain crates in Coop.

### `target_agent=agents-http` — Lindle Backend.Agents

| Lindle agent | Status | Coop skill(s) | Upstream |
|--------------|--------|---------------|----------|
| **Investigation** | Live | `investigate.execute` · `investigate.read` | `POST/GET /agents/investigate…` |
| **Correlation** | Live | `correlate.execute` | `POST /agents/correlate` |
| **Negotiation** | Live | `lindle.negotiate` | `POST /agents/negotiate` |
| **Supplier Portfolio** | Live | `portfolio.optimize` | `POST /agents/optimize-portfolio` |
| **Tenant Profile** | Live | `feedback.execute` · `tenant_profile.read` | `POST /agents/feedback` · `GET …/tenant-profile/{tenantId}` |
| **Contract** | Template drafts | `contract.request` · `contract.draft` · `contract.dpa` · `contract.read` | `/agents/contract/…` |
| **Runs** | Live | `runs.read` | `GET /agents/runs` |
| Legacy | Demo | `task.execute` · `task.read` | opaque `/agents/task.*` |

Skill→route maps are fixed in code (`backends/lindle.rs`).

**Not on Coop yet (Lindle stubs / planned):** Prioritization, Recommendation, Forecasting, Invoice — add when grains expose HTTP.

### `target_agent=mas` — MultiAgentSystem

| Area | Default skills |
|------|----------------|
| Analyze | `finance.read`, `data.read`, `agents.read` |
| Decide | `vote`, `group_chat.execute` |
| Negotiate / risk | `negotiate.execute`, `negotiate.read` |

Defaults fixed in `backends/mas.rs` (procurement-sized).

```mermaid
flowchart LR
  subgraph callers [Callers]
    A[Buyer agent]
    B[Vendor agent]
    O[Caller / demo]
  end
  subgraph coop [Coop hub]
    H[AuthN + RBAC + Trust]
    P[procurement-orchestrator<br/>sequences only]
  end
  subgraph backends [Sibling agents]
    L[agents-http]
    M[mas]
  end
  A -->|A2A| H
  B -->|A2A| H
  O -->|A2A| H
  H --> P
  P -->|dispatch_skill| L
  P -->|dispatch_skill| M
  H --> L
  H --> M
```

### `target_agent=procurement-orchestrator` — in-hub peer

**One skill:** `procurement.sequence` — open a stage with `on` (or inject custom `sequence[]`).  
Enable: default on · disable `COOP_PROCUREMENT_ORCHESTRATOR=0`. See [ORCHESTRATOR.md](./ORCHESTRATOR.md).

**Rule:** orchestrator never embeds RFQ/INS types — only opaque hops. Recipes live in [`journey.rs`](../crates/coop-recipes/src/lib.rs).

### Fleet domain

See [FLEET.md](./FLEET.md). Systems-only roster; principals AuthN separately.  
Counterparties A/B exist only on **contracts** (Lindle), not in Fleet.

| | |
|-|-|
| Default | `procurement` — orchestrator · agents-http · mas · mcp-lindle · pipeworx |
| HTTP | `GET /fleets` · `GET /fleets/{id}` |
| Config | `COOP_FLEETS_JSON` ignored — connect / members APIs |

```mermaid
flowchart LR
  S[Service / Operator] -->|A2A| H[Coop]
  H --> orch[procurement-orchestrator]
  H --> L[agents-http]
  H --> M[mas]
  H --> ML[mcp-lindle]
  H --> PW[pipeworx]
```

---

## Improved path (pilot)

```text
0–1  Register: agents-http + mas + keys + fleet "procurement"
2    on: capability.journey → first signals
3    Insight → on: contract.pipeline.draft → human review
     → on: contract.pipeline.negotiate → on: contract.pipeline.close
4    Readout via mas raport + Lindle persist
```

## Capability journey

Building blocks via `procurement.sequence` + `on: capability.journey` (or Temporal) during phases 0–4. Same fleet as the contract pipeline.

```mermaid
flowchart TB
  P[0 MCP pipe<br/>mcp-lindle pull → pipeworx push] --> D[1 Discover<br/>Exa web_search_exa]
  D --> AN[2 Analyze<br/>MAS finance/data<br/>+ Lindle investigate / correlate / portfolio]
  AN --> DE[3 Decide<br/>MAS vote / group_chat]
  DE --> N[4 Negotiate<br/>MAS negotiate.execute<br/>and/or Lindle lindle.negotiate]
  N --> ACT[5 Act<br/>Lindle contract.* / feedback / investigate]
  ACT --> AU[6 Audit<br/>Coop trust + runs.read]
  P --> LM[(mcp-lindle)]
  P --> PW[(pipeworx)]
  D --> M1[(mas)]
  AN --> M1
  AN --> L1[(agents-http)]
  DE --> M1
  N --> M1
  N --> L1
  ACT --> L1
  AU --> L1
```

| Stage | Backends |
|-------|----------|
| 0. MCP pipe | **mcp-lindle** pull (tenant graph) → **pipeworx** push (OCDS); prior hop results forwarded as `prior_hops` |
| 1. Discover | **exa** `web_search_exa` (live web research; caller supplies `query`) — replaced the unrouted MAS `clutch.read` |
| 2. Analyze | agents-http investigate/correlate/portfolio · MAS finance/data |
| 3. Decide | MAS `vote` / `group_chat.execute` |
| 4. Negotiate | agents-http `lindle.negotiate` · MAS `negotiate.execute` |
| 5. Act | agents-http `contract.*` / `feedback.execute` |
| 6. Audit | agents-http `runs.read` / … |

**Hop table** (also in [`journey.rs`](../crates/coop-recipes/src/lib.rs)):

| Hop id | `target_agent` | Skill |
|--------|----------------|-------|
| `0.pull.suppliers` | `mcp-lindle` | `list-all-suppliers` |
| `0.pull.renewals` | `mcp-lindle` | `renewal-impact-analysis` |
| `0.pull.concentration` | `mcp-lindle` | `supplier-concentration-analysis` |
| `0.push.ocds` | `pipeworx` | `oc_tender_search` |
| `1.discover` | `exa` | `web_search_exa` |
| `2.analyze.investigate` | `agents-http` | `investigate.execute` |
| `2.analyze.correlate` | `agents-http` | `correlate.execute` |
| `2.analyze.finance` | `mas` | `finance.read` |
| `3.decide` | `mas` | `vote` |
| `4.negotiate.mas` | `mas` | `negotiate.execute` |
| `4.negotiate.lindle` | `agents-http` | `lindle.negotiate` |
| `5.act.contract_request` | `agents-http` | `contract.request` |
| `6.audit.runs` | `agents-http` | `runs.read` |

```json
{ "on": "capability.journey", "dry_run": true, "data": { "tenant_id": "acme" } }
```

`1.discover` needs a search query — Exa rejects a call without one, so the hop fails early with `missing required argument \`query\``. Pass it per hop (preferred) or shared:

```json
{ "on": "capability.journey", "data": { "tenant_id": "acme" },
  "steps": { "1.discover": { "query": "Acme Corp company overview", "numResults": 5 } } }
```

Keyless Exa has a low free rate limit (a 429 shows up as a failed hop); connect with `EXA_API_KEY` for real runs. `dry_run: true` now reports `planned_unsupported_skill` when an agent is connected but lacks the hop's skill.

Connect MCP systems on the same fleet first (`id=mcp-lindle` · `id=pipeworx` · `id=exa`). Stdio sinks (Kendrickjr / Zavora) need an HTTP bridge before connect — not a third Temporal workflow.

---

## Contract pipeline (Journey to Autonomy · Stage 02)

Three stages as domain events. Drafts from data; DPA first-class. Human gates stop the run — response includes `next`.

### `contract.pipeline.draft`

```mermaid
flowchart LR
  R[contract.request] --> M[contract.draft]
  M --> D[contract.dpa]
  D --> NDA[contract.nda planned]
  NDA --> H1{{human.review_drafts}}
  H1 -. next .-> N[contract.pipeline.negotiate]
```

```json
{
  "on": "contract.pipeline.draft",
  "data": {
    "recordCount": 50000,
    "dataBytes": 12000000,
    "dataCategories": ["commercial", "contact"],
    "counterpartyA": "BuyerCo",
    "counterpartyB": "VendorCo",
    "purpose": "Pilot spend analytics",
    "effectiveDate": "2026-12-05",
    "deliveryDate": "2027-01-15",
    "feeTotal": 25000,
    "currency": "EUR"
  }
}
```

**Draft pack (target):** MSA + DPA + **NDA** PDFs + structured **term pack** (effective / delivery / term-end dates, fee schedule, NDA survival, jurisdiction).  
**Today:** MSA + DPA + commercialTerms (dates/fee); NDA still TODO (Lindle #21 A1b).

### `contract.pipeline.negotiate` (after drafts approved)

```json
{ "on": "contract.pipeline.negotiate" }
```

Hops: `negotiate.execute` → `lindle.negotiate` → «approve_terms» → `next: contract.pipeline.close`.

**Term handoff (planned):** negotiate debates / briefs against the draft **term pack** (dates, fee, NDA duration as levers). `approve_terms` writes agreed deltas and regenerates PDFs — see Lindle [CONTRACT_AGENT_IMPROVEMENT.md](../../Lindle/docs/plan(todo)/CONTRACT_AGENT_IMPROVEMENT.md) Track **D**.

### `contract.pipeline.close`

```json
{ "on": "contract.pipeline.close" }
```

Hops: risk/compliance `vote` → «legal» → «signature».

**Lindle Contract Agent:** drafts MSA/DPA (+ **NDA planned**) from data. Endpoints: `POST /agents/contract/request|draft|dpa` (+ `nda` planned).

### Temporal / LangGraph

| Tool | Where | Doc |
|------|-------|-----|
| In-hub orchestrator | Demos now | this file + [ORCHESTRATOR.md](./ORCHESTRATOR.md) |
| **Temporal** | **Starts fleets**; durable contract pipeline + human gates | [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [FLEET.md](./FLEET.md) |
| **LangGraph** | Inside Lindle/MAS hops (MSA/DPA/negotiate brains) | [TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md) · [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) |

Temporal = *when*; LangGraph = *how*; Coop = auth + route. Neither ships inside `coop-gateway`. Workstream **#4** (pair with LangGraph): [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md).

---

## Implementation sub-plans

### SP-0 — Hub wiring (done / verify)

| # | Task | Done when |
|---|------|-----------|
| 0.1 | AgentsHttp skill→route catalog for all live Lindle agents + Contract | Skills appear on Agent Card when `AGENTS_SERVICE_URL` set |
| 0.2 | MasHttp procurement defaults | `vote` / `negotiate.execute` still work |
| 0.3 | In-hub `procurement-orchestrator` + journey `on` events | Dry-run `capability.journey` / `contract.pipeline.*` |
| 0.4 | Docs: ORCHESTRATOR + this file list skills | — |

### SP-1 — Auth principals for contract pipeline

| # | Task | Done when |
|---|------|-----------|
| 1.1 | Demo principal `operator` with distinct `tenant_id` | Two API keys; scopes allow contract + negotiate |
| 1.2 | Scope matrix: A may `contract.request`; B may `contract.draft`; both may MAS negotiate/vote | Unauthorized side gets 403 |
| 1.3 | Pilot orchestrator principal (Service/Operator) for capability journey | Can call both adapters |

### SP-2 — Contract pipeline Stage 02 demo

| # | Task | Done when |
|---|------|-----------|
| 2.1 | `on: contract.pipeline.draft` live (no `dry_run`) | Round-trip JSON with `contractId` |
| 2.2 | Continue `on: contract.pipeline.negotiate` after review | Artifact returned |
| 2.3 | Optional `lindle.negotiate` briefing for buyer tenant | Briefing JSON |
| 2.4 | `on: contract.pipeline.close` risk/compliance votes | Two MAS hops |
| 2.5 | Stop before legal/signature (or stub record) | Documented cutoff |

### SP-3 — Capability journey pilot slice (phases 2→4)

| # | Task | Done when |
|---|------|-----------|
| 3.1 | Phase 2: `on: capability.journey` (or subset inject) | Top insights ranked |
| 3.2 | Phase 3: one insight → enter contract pipeline (SP-2) | Savings-log style artifact |
| 3.3 | Phase 3 extras: `portfolio.optimize` / `feedback.execute` as needed | Optional |
| 3.4 | Phase 4: MAS `raport.consult` + Lindle persist stub | Readout package |

### SP-4 — Contract Agent → real (Lindle)

| # | Task | Done when |
|---|------|-----------|
| 4.1 | LLM/template draft body | `status != stub` — **partial:** template MSA/DPA + QuestPDF (commercial fields); not LLM polish yet |
| 4.2 | Persist request/draft to Neo4j or CLM read-model | Reload via `contract.read` |
| 4.3 | Wire requestRef validation (B’s draft must reference A’s id) | Reject orphan drafts |
| 4.4 | (Later) Invoice Agent after Contract is real | Separate SP |
| 4.5 | Legal depth + PDF design + **NDA** + term dates | Lindle [CONTRACT_AGENT_IMPROVEMENT.md](../../Lindle/docs/plan(todo)/CONTRACT_AGENT_IMPROVEMENT.md) #21 — A1b NDA, A1 dates, design B*, integrate C* |
| 4.6 | Negotiate→close **term pack** handoff | Same plan Track **D** — pass dates/fee/NDA into negotiate; `approve_terms` deltas + re-render |

**Lindle plan (legal + design + sequences):** [CONTRACT_AGENT_IMPROVEMENT.md](../../Lindle/docs/plan(todo)/CONTRACT_AGENT_IMPROVEMENT.md) — A0/B0 shipped; next **NDA (A1b)** + dates (A1) + negotiate Track D.

### SP-5 — Hardening

| # | Task | Done when |
|---|------|-----------|
| 5.1 | `COOP_PEERS_JSON` pilot-orchestrator peer (optional) | Peer can sequence only |
| 5.2 | Langfuse spans per skill hop | [TODO_LANGFUSE.md](./TODO_LANGFUSE.md) |
| 5.3 | No vendor/Lindle secrets in Agent Cards | Card review |

---

## Follow-on plans (separate docs)

| Plan | Doc |
|------|-----|
| Temporal — durable sequence + human gates | [TODO_TEMPORAL.md](./TODO_TEMPORAL.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) |
| Pre-pilot Analysis — ask / collect / Lindle-fit | [PLAN_PREPILOT.md](./PLAN_PREPILOT.md) |
| LangGraph — draft/negotiate hop reasoning | [TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md) · [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) |
| DevOps — Cloud Run / Temporal Cloud / Redis | [TODO_DEVOPS.md](./TODO_DEVOPS.md) · [DEPLOY.md](./DEPLOY.md) |
| Platform — store / MCP / Langfuse | [TODO_PLATFORM.md](./TODO_PLATFORM.md) |
| Contract Agent legal + PDF design (Lindle) | [CONTRACT_AGENT_IMPROVEMENT.md](../../Lindle/docs/plan(todo)/CONTRACT_AGENT_IMPROVEMENT.md) |

---

## Checklist (rollup)

- [x] Register all **existing** Lindle agents on Coop `agents-http` (+ Contract stub)
- [x] Document capability journey + contract pipeline with concrete skills
- [x] Register in-hub peer + `on` journey events in `journey.rs`
- [x] Fleet domain (agent / system) + `GET /fleets` — [FLEET.md](./FLEET.md)
- [ ] SP-1 principals A/B (+ per-hop auth if orchestrator must switch principals)
- [ ] SP-2 Contract pipeline live demo (no `dry_run`, real Lindle + MAS)
- [ ] SP-3 Capability journey pilot slice live
- [ ] SP-4 Contract Agent beyond stub (4.1 partial; **4.5** NDA/dates/design; **4.6** negotiate term pack)
- [ ] SP-5 hardening / Langfuse
- [ ] [TODO_TEMPORAL.md](./TODO_TEMPORAL.md) (T1–T5+)
- [ ] [TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md) (L1–L5)
- [ ] [TODO_DEVOPS.md](./TODO_DEVOPS.md)
- [ ] [TODO_PLATFORM.md](./TODO_PLATFORM.md)
- [ ] Invoice Agent (after SP-4)
- [ ] Stage 03 autonomy: mark steps 1–6 AUTO; signature stays human boundary

## Open decisions

1. **Orchestrator auth** — single caller for whole sequence vs re-auth per hop as A/B?
2. **Vendor access** — shared Coop only, or per-tenant hubs?
3. **Dual negotiate** — always MAS + Lindle briefing, or MAS-only for Stage 02?
4. **Risk/compliance skills** — reuse `vote`/`chat` vs dedicated MAS routes later?
5. **Pilot HITL gates** — which phases stay human-required?

## Non-goals (v0)

- No RFQ/INS/contract **payload** types in Coop (Fleet membership is OK — see [FLEET.md](./FLEET.md))
- No auto-forward Lindle ↔ MAS **except** via explicit `procurement.sequence`
- No vendor secrets in Agent Cards
- No write-back to customer ERP/CLM (Pilot Zero-Friction: read-only)
