# TODO — Coop × procurement architecture

Intent / session notes. Spine: [ARCHITECTURE.md](./ARCHITECTURE.md).  
No RFQ/INS payloads in Coop; Fleet is roster only; contract counterparties stay in Lindle.

## How it fits Coop

| Piece | Role |
|-------|------|
| Hub | Auth + route `/a2a` |
| Fleet `procurement` | Who speaks (`agent`) vs who is called (`system`) |
| `procurement.sequence` | Demo multi-hop |
| Temporal | Starts fleet runs + durable gates ([PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md)) |
| Flow 1 + Flow 2 | Both through the **same** fleet |

**Register adapters + identity + fleet → then sequence (or Temporal.start).**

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
  P2 -. contract action loop .-> CF[Flow 2]
  CF --> P3
```

| Pilot phase | Automate via Coop |
|-------------|-------------------|
| **0 Kickoff** | Orchestrator → principals; optional `tenant_profile.read` |
| **1 Access & connect** | Ingest confirmations as A2A tasks (Lindle owns connectors) |
| **2 First signals** | `investigate.*` / `correlate.*` / `runs.read` + MAS `vote` |
| **3 Deepening** | **Flow 2** + `lindle.negotiate` / `portfolio.optimize` / `feedback.execute` |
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

Override: `AGENTS_ROUTES_JSON`. Filter: `COOP_AGENTS_SKILLS`.

**Not on Coop yet (Lindle stubs / planned):** Prioritization, Recommendation, Forecasting, Invoice — add when grains expose HTTP.

### `target_agent=mas` — MultiAgentSystem

| Area | Default skills |
|------|----------------|
| Analyze | `finance.read`, `data.read`, `agents.read` |
| Decide | `vote`, `group_chat.execute` |
| Negotiate / risk | `negotiate.execute`, `negotiate.read` |

Extra MAS routes (linkedin, youtube, …): `MAS_ROUTES_JSON`.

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

**One skill:** `procurement.sequence` — caller passes `sequence[{target_agent, skill, human_gate?}]`.  
Enable: default on · disable `COOP_PROCUREMENT_ORCHESTRATOR=0`. See [ORCHESTRATOR.md](./ORCHESTRATOR.md).

**Rule:** orchestrator never embeds RFQ/INS types — only runs opaque hops. Flow recipes live in docs (below), not in Rust.

### Fleet domain

See [FLEET.md](./FLEET.md). Roles: **agent** (speaks) vs **system** (orchestrator / backends).  
Counterparties A/B exist only on **contracts** (Lindle), not in Fleet.

| | |
|-|-|
| Default | `procurement` — agent-a + agent-b + orchestrator/Lindle/MAS (system) |
| HTTP | `GET /fleets` · `GET /fleets/{id}` |
| Config | `COOP_FLEETS_JSON` |

```mermaid
flowchart LR
  a[agent-a] -->|A2A| H[Coop]
  b[agent-b] -->|A2A| H
  H --> orch[system orchestrator]
  H --> L[system agents-http]
  H --> M[system mas]
```

---

## Improved path (pilot)

```text
0–1  Register: agents-http + mas + keys + fleet "procurement"
2    Flow 1 hops → first signals (investigate / correlate / vote)
3    Insight → contract action → Flow 2a (MSA+DPA) → human review
     → Flow 2b (negotiate / risk / compliance / legal / signature)
4    Readout via mas raport + Lindle persist
```

## Flow 1 — Capability journey (with real skills)

Building blocks via `procurement.sequence` (or Temporal) during phases 0–4. Same fleet as Flow 2.

```mermaid
flowchart TB
  D[1 Discover<br/>MAS clutch / linkedin] --> AN[2 Analyze<br/>MAS finance/data<br/>+ Lindle investigate / correlate / portfolio]
  AN --> DE[3 Decide<br/>MAS vote / group_chat]
  DE --> N[4 Negotiate<br/>MAS negotiate.execute<br/>and/or Lindle lindle.negotiate]
  N --> ACT[5 Act<br/>Lindle contract.* / feedback / investigate]
  ACT --> AU[6 Audit<br/>Coop trust + runs.read]
  D --> M1[(mas)]
  AN --> M1
  AN --> L1[(agents-http)]
  DE --> M1
  N --> M1
  N --> L1
  ACT --> L1
  AU --> L1
```

| Stage | Lindle (`agents-http`) | MAS (`mas`) |
|-------|------------------------|-------------|
| 1. Discover | — | `clutch.read` / `linkedin.search` |
| 2. Analyze | `investigate.execute`, `correlate.execute`, `portfolio.optimize`, `tenant_profile.read` | `finance.read`, `data.read` |
| 3. Decide | — | `vote`, `group_chat.execute` |
| 4. Negotiate | `lindle.negotiate` (tenant briefing) | `negotiate.execute` (sim / debate) |
| 5. Act | `contract.request` / `contract.draft`, `feedback.execute` | — |
| 6. Audit | `runs.read`, `investigate.read`, `contract.read` | — |

**How Coop talks to each agent (Flow 1):**

| Hop id | `target_agent` | Skill |
|--------|----------------|-------|
| `1.discover` | `mas` | `clutch.read` |
| `2.analyze.investigate` | `agents-http` | `investigate.execute` |
| `2.analyze.correlate` | `agents-http` | `correlate.execute` |
| `2.analyze.finance` | `mas` | `finance.read` |
| `3.decide` | `mas` | `vote` |
| `4.negotiate.mas` | `mas` | `negotiate.execute` |
| `4.negotiate.lindle` | `agents-http` | `lindle.negotiate` |
| `5.act.contract_request` | `agents-http` | `contract.request` |
| `6.audit.runs` | `agents-http` | `runs.read` |

Invoke: `skill=procurement.sequence` with the hop table as `sequence[]` (optional `dry_run:true`).

---

## Flow 2 — Contract pipeline (Journey to Autonomy · Stage 02)

Two phases as **documented sequences** (not Coop presets). Drafts from data; DPA first-class. Human gates stop the run — after approval, send the **next** sequence only.

### Flow 2a — draft

```mermaid
flowchart LR
  R[contract.request] --> M[contract.draft]
  M --> D[contract.dpa]
  D --> H1{{human.review_drafts}}
  H1 -. next call .-> N[Flow 2b sequence]
```

```json
{
  "sequence": [
    {"id": "1", "target_agent": "agents-http", "skill": "contract.request"},
    {"id": "2", "target_agent": "agents-http", "skill": "contract.draft"},
    {"id": "3", "target_agent": "agents-http", "skill": "contract.dpa"},
    {"id": "4", "target_agent": "human", "skill": "human.review_drafts", "human_gate": true}
  ],
  "data": {
    "recordCount": 50000,
    "dataBytes": 12000000,
    "dataCategories": ["commercial", "contact"],
    "counterpartyA": "BuyerCo",
    "counterpartyB": "VendorCo",
    "purpose": "Pilot spend analytics"
  }
}
```

### Flow 2b — negotiate (after drafts approved)

```json
{
  "sequence": [
    {"id": "1", "target_agent": "mas", "skill": "negotiate.execute"},
    {"id": "2", "target_agent": "agents-http", "skill": "lindle.negotiate"},
    {"id": "3", "target_agent": "human", "skill": "human.approve_terms", "human_gate": true}
  ]
}
```

Then risk/compliance + closing gates as further short sequences:

```json
{
  "sequence": [
    {"id": "1", "target_agent": "mas", "skill": "vote"},
    {"id": "2", "target_agent": "mas", "skill": "vote"},
    {"id": "3", "target_agent": "human", "skill": "human.legal_approval", "human_gate": true},
    {"id": "4", "target_agent": "human", "skill": "human.signature", "human_gate": true}
  ]
}
```

**Lindle Contract Agent:** drafts MSA/DPA from data. Endpoints: `POST /agents/contract/request|draft|dpa`.

### Temporal / LangGraph

| Tool | Where | Doc |
|------|-------|-----|
| In-hub orchestrator | Demos now | this file + [ORCHESTRATOR.md](./ORCHESTRATOR.md) |
| **Temporal** | **Starts fleets**; durable Flow 2 + human gates (worker → Coop) | [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [FLEET.md](./FLEET.md) |
| **LangGraph** | Inside Lindle/MAS hops (MSA/DPA/negotiate brains) | [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) |

Temporal = *when*; LangGraph = *how*; Coop = auth + route. Neither ships inside `coop-gateway`.

---

## Implementation sub-plans

### SP-0 — Hub wiring (done / verify)

| # | Task | Done when |
|---|------|-----------|
| 0.1 | AgentsHttp skill→route catalog for all live Lindle agents + Contract | Skills appear on Agent Card when `AGENTS_SERVICE_URL` set |
| 0.2 | MasHttp procurement defaults | `vote` / `negotiate.execute` still work |
| 0.3 | In-hub `procurement-orchestrator` with `procurement.sequence` only | Dry-run / live hops from caller `sequence[]` |
| 0.4 | Docs: ORCHESTRATOR + this file list skills | — |

### SP-1 — Auth principals for Flow 2

| # | Task | Done when |
|---|------|-----------|
| 1.1 | Demo principals `agent-a` / `agent-b` with distinct `tenant_id` | Two API keys; scopes allow contract + negotiate |
| 1.2 | Scope matrix: A may `contract.request`; B may `contract.draft`; both may MAS negotiate/vote | Unauthorized side gets 403 |
| 1.3 | Pilot orchestrator principal (Service/Operator) for Flow 1 sequencing | Can call both adapters |

### SP-2 — Flow 2 Stage 02 demo script

| # | Task | Done when |
|---|------|-----------|
| 2.1 | Script/curl: A `contract.request` → B `contract.draft` via Coop | Round-trip JSON with `contractId` |
| 2.2 | Append MAS `negotiate.execute` with both sides’ terms in message data | Artifact returned |
| 2.3 | Optional `lindle.negotiate` briefing for buyer tenant | Briefing JSON |
| 2.4 | Risk + compliance via `vote` (or `chat.execute`) | Two MAS hops |
| 2.5 | Stop before legal/signature (or stub record) | Documented cutoff |

### SP-3 — Flow 1 pilot slice (phases 2→4)

| # | Task | Done when |
|---|------|-----------|
| 3.1 | Phase 2: `investigate.execute` + `correlate.execute` + optional MAS `vote` | Top insights ranked |
| 3.2 | Phase 3: one insight → enter Flow 2 (SP-2) | Savings-log style artifact |
| 3.3 | Phase 3 extras: `portfolio.optimize` / `feedback.execute` as needed | Optional |
| 3.4 | Phase 4: MAS `raport.consult` + Lindle persist stub | Readout package |

### SP-4 — Contract Agent → real (Lindle)

| # | Task | Done when |
|---|------|-----------|
| 4.1 | LLM/template draft body | `status != stub` |
| 4.2 | Persist request/draft to Neo4j or CLM read-model | Reload via `contract.read` |
| 4.3 | Wire requestRef validation (B’s draft must reference A’s id) | Reject orphan drafts |
| 4.4 | (Later) Invoice Agent after Contract is real | Separate SP |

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
| Temporal — durable sequence + human gates | [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) |
| LangGraph — draft/negotiate hop reasoning | [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) |

---

## Checklist (rollup)

- [x] Register all **existing** Lindle agents on Coop `agents-http` (+ Contract stub)
- [x] Document Flow 1 / Flow 2 with concrete skills
- [x] Register in-hub peer `procurement-orchestrator` (`procurement.sequence` only)
- [x] Fleet domain (agent / system) + `GET /fleets` — [FLEET.md](./FLEET.md)
- [ ] SP-1 principals A/B (+ per-hop auth if orchestrator must switch principals)
- [ ] SP-2 Flow 2 live demo (orchestrator without `dry_run`, real Lindle + MAS)
- [ ] SP-3 Flow 1 pilot slice live
- [ ] SP-4 Contract Agent beyond stub
- [ ] SP-5 hardening / Langfuse
- [ ] [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) (T1–T6)
- [ ] [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) (L1–L5)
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
