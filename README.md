# Coop

A2A **auth hub**: callers authenticate here; Coop routes one skill to a registered adapter (Lindle `agents-http`, MAS, MCP, peers, in-hub demo sequencer). Deal truth stays in Lindle; durable waits stay in Temporal. Four internal bounded contexts — **Identity · Registry · Routing · Process** — see [BOUNDED_CONTEXTS](docs/BOUNDED_CONTEXTS.md).

**Deep docs:** [BOUNDED_CONTEXTS](docs/BOUNDED_CONTEXTS.md) · [ARCHITECTURE](docs/ARCHITECTURE.md) · [PROCESS](docs/PROCESS.md) · [ENV](docs/ENV.md) · [STORE / Iris](docs/STORE.md) · [FLEET](docs/FLEET.md) · [MCP procurement connect](docs/PLAN_MCP_PROCUREMENT.md) · [ORCHESTRATOR](docs/ORCHESTRATOR.md) · [DEPLOY](docs/DEPLOY.md) · [COOP5_AGENTS](docs/COOP5_AGENTS.md)

---

## Design

### Hub in one picture

```mermaid
flowchart LR
  subgraph callers [Who calls]
    A[Operator / Service]
    S[Service / Temporal]
    UI[Operator / UI]
  end

  subgraph hub [coop-gateway]
    CARD["GET /.well-known/agent.json"]
    A2A["POST /a2a"]
    CONN["POST /agents/connect"]
    FLEETS["GET /fleets · fleet runs"]
    AUTH[AuthN · Trust · RBAC]
  end

  subgraph backends [Who is invoked]
    L[agents-http → Lindle]
    M[mas → MultiAgentSystem]
    MCP[mcp]
    SEQ[procurement-orchestrator demo]
  end

  Iris[(Iris Redis\nprincipals · agents · fleets)]

  A --> A2A
  S --> A2A
  UI --> FLEETS
  A2A --> AUTH
  CONN --> AUTH
  AUTH --> L & M & MCP & SEQ
  Iris --> AUTH
  CARD -.-> A2A
```

### Fundamentals (desired)

Coop should only:

1. **Know who** is calling — AuthN + trust + RBAC  
2. **Know who may be invoked** — durable registry (Iris) + fleet roster  
3. **Route one skill** to the right backend securely  

```mermaid
flowchart TB
  subgraph keep [Keep in Coop]
    G[Gateway + AuthN/Z]
    R[Iris registry + fleets]
    T[Thin HTTP / MCP adapters]
  end

  subgraph elsewhere [Keep elsewhere]
    LG[LangGraph reasoning → Lindle / MAS]
    TW[Temporal durable waits → coop-temporal worker]
    DD[Deal / RFQ / contract models → Lindle]
  end

  Caller --> G --> R --> Adapters
  Adapters --> Lindle & MAS & MCP
  TW -->|/a2a Service key| G
```

### Observe → diff → reconcile

Treat the product like a controller: **observe current → diff vs desired → act → re-observe**.

```text
        ┌─────────────────────────────────────────┐
        ▼                                         │
   observe current ──► diff vs desired ──► act ───┘
```

| Area | Current (observed) | Desired |
|------|--------------------|---------|
| Hub | AuthN · trust · RBAC · Agent Card · `/a2a` · `/agents/connect` · `/fleets` (+ run APIs) | Same; thinner gateway over time |
| Adapters | `agents-http` · `mas` · MCP · peers · in-hub sequencer | Iris-backed connect; sequencer = demo only |
| Orchestration | In-hub `procurement.sequence` **and** Temporal (ContractPipeline, PrePilot, Onboarding) | **Temporal** for prod waits; sequencer = dry_run / demo |
| Registry | Redis Iris (+ env/memory fallback) | Iris required in prod (`COOP_REQUIRE_REDIS=1`) |
| Deal truth | Lindle | Lindle only |
| Reasoning | Templates / stubs in hops | LangGraph inside Lindle/MAS — not in gateway |

### Journey spine (Temporal)

```mermaid
flowchart LR
  PP[PrePilotAnalysis] --> OB[TenantOnboarding]
  OB --> CJ[CapabilityJourney]
  CJ --> CP[ContractPipeline]
```

| Workflow | Role | Status |
|----------|------|--------|
| **PrePilotAnalysis** | Ask → collect → synthesize → review; handoff to onboard | MVP on this branch — [PLAN_PREPILOT](docs/PLAN_PREPILOT.md) |
| **TenantOnboarding** | Provision → review tenant (−1→0) | MVP on this branch — [PLAN_ONBOARDING](docs/PLAN_ONBOARDING.md) |
| **CapabilityJourney** | Discover → … → audit | Planned after draft is solid |
| **ContractPipeline** | Draft → negotiate → close with human gates | Draft+gate scaffold — [PLAN_TEMPORAL](docs/PLAN_TEMPORAL.md) |

Fleet composition: **one fleet per company / pilot**, not per backend. Lindle is the primary system; add `mas` / `mcp` on the same roster when needed. Details: [FLEET.md](docs/FLEET.md).

### Flows

Every authenticated call shares the same Identity gate: **AuthN → Principal + proof → assurance → permission → (fleet membership when required)**. Deep dive: [A2A_AUTH_AND_FLOW](docs/A2A_AUTH_AND_FLOW.md) · [PLAN_AUTH_TRUST](docs/PLAN_AUTH_TRUST.md).

```mermaid
flowchart TB
  subgraph shared [Shared gate]
    Bearer[Authorization Bearer] --> AuthN[Identity AuthN]
    AuthN --> Princ[Principal + AssuranceLevel]
    Princ --> Perm[Scope permission ∧ min assurance]
  end

  subgraph surfaces [Hub surfaces]
    Prov["Admin: /identity/principals*"]
    Fleet["Fleet CRUD: /fleets*"]
    Conn["Connect: POST /agents/connect"]
    A2A["Invoke: POST /a2a"]
    Runs["Runs: /fleets/{id}/runs*"]
  end

  Perm --> Prov & Fleet & Conn & A2A & Runs
  Conn --> Iris[(Redis roster)]
  Fleet --> Iris
  Prov --> Iris
  A2A --> Mem[Fleet co-membership]
  Mem --> Adapt[Adapters → Lindle / MAS / MCP / peers]
  Runs --> Temp[Temporal worker]
  Temp -->|Service key /a2a| A2A
```

| Flow | Who | What happens |
|------|-----|----------------|
| **1. Provision** | Admin | Create/update principal → mint/revoke API key in Redis (`policy:write` + High assurance). [PLAN_IDENTITY_PROVISION](docs/PLAN_IDENTITY_PROVISION.md) |
| **2. Fleet lifecycle** | Service/Admin | `POST /fleets` → add/remove members (`If-Match`) → roster in Redis. Fail-closed membership. [PLAN_FLEETS](docs/PLAN_FLEETS.md) |
| **3. Connect** | Service/Admin | `POST /agents/connect` registers a backend URL on a fleet (`agent:register` + High). Runtime adapter; Iris persistence still evolving |
| **4. A2A invoke** | Operator / Service / peer | `POST /a2a` `message/send` → skill→scope → fleet co-members → one adapter hop. Empty roster denies unless `COOP_DEV_OPEN_FLEETS=1` |
| **5. Fleet runs** | Operator / Service | Start/signal/read Temporal workflows via `/fleets/{id}/runs*`; worker calls back hub with Service key |
| **6. Whoami / card** | Any / public | `GET /whoami` (AuthN) · `GET /.well-known/agent.json` (advertise skills) |

**Local demos:** SharedSecret keys are Low assurance. Compose sets `COOP_DEV_ASSURANCE_RELAX=1` so Service/Admin can still hit High-min routes without OIDC/mTLS. Leave both that and `COOP_DEV_OPEN_FLEETS` **off** in prod — [ENV](docs/ENV.md).

Typical pilot path: provision keys → create fleet + members → connect systems → A2A / Temporal runs on that fleet.

---

## Opportunities (open)

Ideas we want to keep open — not committed designs. Challenge them; pick when a pilot forces a choice.

| Opportunity | Why it matters | Open question |
|-------------|----------------|---------------|
| **Systems-only fleets** | Drop `role: agent` speakers; gates = authenticated membership | When to break demo keys vs real peers? |
| **Connect → Iris persistence** | `POST /agents/connect` should mint durable `coop:agent:*` | API-key mint UX + rotation? |
| **Exa / SO as MCP systems** | Web research without stuffing tools into Lindle | Auth style (`x-api-key`) + Discover hop or separate skill? |
| **Result store** | Audit hop/stage artifacts across Temporal + `/a2a` | `coop:result:*` vs Iris vs hybrid? |
| **Langfuse / traces** | Hub-level observability without owning LLM spans | Gateway spans only, or deep into adapters? |
| **CapabilityJourney** | First “signals” product path before contracts | After ContractPipeline draft, or parallel MVP? |
| **Multi-tenant principals** | Default Lindle `tenantId` from `principal.tenant_id` | Required for pre-pilot fleets at scale |
| **Redis Iris modules** | Intent router / context gateway as optional façades | Must not bypass hub RBAC — [REDIS_IRIS](docs/REDIS_IRIS.md) |
| **Coop5 agent roster** | Named hub agents productized | [COOP5_AGENTS](docs/COOP5_AGENTS.md) — which ship first? |

---

## Backlog

Canonical checklists live in the TODO docs (six workstreams, two per person). This table is the **README index** — update the linked file when you close items.

| # | Workstream | Backlog | Plan / runbook |
|---|------------|---------|----------------|
| 1 | **Hub / fleet** | [TODO_ARCHITECTURE](docs/TODO_ARCHITECTURE.md) — Iris merge, systems-only fleets, connect persistence | [ARCHITECTURE](docs/ARCHITECTURE.md) · [FLEET](docs/FLEET.md) · [STORE](docs/STORE.md) |
| 2 | **Temporal** | [TODO_TEMPORAL](docs/TODO_TEMPORAL.md) — live Lindle draft hops, negotiate/close, CapabilityJourney, Temporal Cloud client | [PLAN_TEMPORAL](docs/PLAN_TEMPORAL.md) · [PLAN_PREPILOT](docs/PLAN_PREPILOT.md) · [PLAN_ONBOARDING](docs/PLAN_ONBOARDING.md) |
| 3 | **LangGraph** | [TODO_LANGGRAPH](docs/TODO_LANGGRAPH.md) — hop reasoning in Lindle/MAS only | [PLAN_LANGGRAPH](docs/PLAN_LANGGRAPH.md) |
| 4 | **Procurement** | [TODO_PROCUREMENT](docs/TODO_PROCUREMENT.md) — pilot hops, align/drop unrouted skills | [STRATEGY_PROCUREMENT](docs/STRATEGY_PROCUREMENT.md) · [ORCHESTRATOR](docs/ORCHESTRATOR.md) |
| 5 | **DevOps** | [TODO_DEVOPS](docs/TODO_DEVOPS.md) — Terraform apply, Cloud Run cutover, Temporal Cloud, Redis Cloud | [DEPLOY](docs/DEPLOY.md) · [ENV](docs/ENV.md) |
| 6 | **Platform** | [TODO_PLATFORM](docs/TODO_PLATFORM.md) — result store, Exa/SO MCP, Langfuse | [PLAN_EXA](docs/PLAN_EXA.md) · [REDIS_IRIS](docs/REDIS_IRIS.md) |

**Suggested seats:** A = Hub + Temporal · B = LangGraph + Procurement · C = DevOps + Platform.

### Near-term backlog snapshot

- [ ] Prod Iris: `COOP_REQUIRE_REDIS=1`; env only seeds empty Redis once  
- [ ] Persist `/agents/connect` into Iris (`coop:agent:*` + key mint)  
- [x] Collapse fleet `role: agent` → systems-only; drop demo `agent-a` / `agent-b`  
- [ ] Mark in-hub `procurement.sequence` demo-only; Temporal = prod waits  
- [ ] ContractPipeline: live Lindle draft hops; then negotiate + close  
- [ ] CapabilityJourney workflow #2  
- [x] Temporal Cloud client TLS/`TEMPORAL_API_KEY` ([DEPLOY](docs/DEPLOY.md)) — ops cutover still open  
- [ ] Cloud Run gateway + worker via Coop Terraform / Actions  
- [ ] Exa MCP system backend + optional Discover  
- [ ] Result store decision + first write path  
- [ ] Default outbound Lindle `tenantId` from principal  
- [ ] Align or drop unrouted hops (`clutch.read`, Exa Discover)

---

## Quick start

### Docker (Coop + Temporal)

```bash
./scripts/up.sh          # Redis + coop-gateway :7090 + Temporal :7233 / UI :8088 + worker
./scripts/demo-draft.sh  # ContractPipeline draft → approve gate
./scripts/down.sh
```

Defaults: local Redis, dev encryption key, agents stub, `COOP_DRY_RUN=1`. See [STORE](docs/STORE.md) · [ENV](docs/ENV.md).

```bash
curl -s http://127.0.0.1:7090/health   # liveness
curl -s http://127.0.0.1:7090/ready    # Redis · Temporal · agents · BCs (503 if not ready)
```

### Local cargo

```bash
cargo run -p coop-a2a --bin coop-gateway   # :7090
# open http://127.0.0.1:7090/  — hub API + WAW MVP agent site (manifest, network, BYOK runtime)
```

### Connect adapters (runtime)

```bash
curl -sS -X POST http://127.0.0.1:7090/agents/connect \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"base_url":"http://127.0.0.1:8080","auth_secret":"…","fleet_id":"procurement"}'
```

### Procurement MCP tools / skills

Fleet `procurement` connects MCP backends. Skill name on `/a2a` = MCP tool name (`tools/call`). Connect/smoke runbook: [PLAN_MCP_PROCUREMENT](docs/PLAN_MCP_PROCUREMENT.md). Local: `./scripts/up-procurement-mcp.sh` then `./scripts/run-capability-journey-acme.sh`.

#### `mcp-lindle` — tenant graph (source)

Requires real Lindle tenant (`tenant_id` / `X-Tenant-ID`).

| Skill | What it does |
|-------|----------------|
| `list-all-suppliers` | Enumerate suppliers on the tenant graph |
| `list-all-contracts` | Enumerate contracts for the tenant |
| `list-all-invoices` | Enumerate invoices for the tenant |
| `supplier-lookup` | Look up one supplier by id/name |
| `vendor-risk-analysis` | Risk profile for a vendor/supplier |
| `top-risk-suppliers` | Ranked high-risk suppliers |
| `renewal-impact-analysis` | Contracts renewing in a window (`days_ahead`) and impact |
| `supplier-concentration-analysis` | Spend/volume concentration across suppliers |
| `obligation-status-check` | Status of contractual obligations |
| `contract-dependency-lookup` | Dependencies between contracts / related entities |

#### `pipeworx` — Open Contracting (OCDS)

Live public procurement. Auth optional (anonymous OK; Bearer if rate-limited).

| Skill | What it does |
|-------|----------------|
| `oc_coverage` | Per-country publisher, release/process counts, freshness — call first |
| `oc_tender_search` | Free-text search (title/buyer/description) + `query` / `country` / `status` / `category` / `min_value` / `days` / `limit` |
| `oc_recent` | Newest releases first |
| `oc_process_history` | Full release history for one OCID (tender → award → contract) |

#### `mcp-enterprise-proc` — Kendrickjr (bridged)

Connect script registers a subset; upstream has more (policy RAG, tender gen, ERP).

| Skill | What it does |
|-------|----------------|
| `search_policy` | RAG search over procurement policies / regulations |
| `assess_supplier_risk` | Supplier risk assessment |
| `check_budget_availability` | Budget check for an amount / code |
| `generate_rfq` | Generate an RFQ document |
| `spend_by_category` | Spend analytics by category |

#### `mcp-zavora-proc` — S2P sandbox (bridged)

In-memory until tools write (37 tools upstream).

| Skill | What it does |
|-------|----------------|
| `supplier_list` | List sandbox suppliers |
| `supplier_get` | Supplier details |
| `rfq_create` | Create RFQ to multiple suppliers |
| `spend_analysis` | Spend by supplier/category |

#### `mcp-zavora-supplier` — SRM sandbox (bridged)

34 tools upstream (certs, POs, audits, risk).

| Skill | What it does |
|-------|----------------|
| `list_suppliers` | List suppliers |
| `get_supplier` | Supplier details |
| `find_item_sources` | Rank supplier offers for an item |
| `scorecard` | Performance scorecard (delivery, quality, audit → A–D) |

#### Orchestrator

| Skill | Agent | What it does |
|-------|-------|----------------|
| `procurement.sequence` | `procurement-orchestrator` | Runs recipe hops (`on` + optional `sequence[]`); each hop → one MCP skill above |

Redis `coop:result:{task_id}` stores `artifact_json` + **`hops_json`** (`id` / `target_agent` / `skill` / `status`).

### Lindle tenant scenarios (multi-MCP)

Pull **from** `mcp-lindle` (tenant SoT), then **push** briefing into sinks: `pipeworx` (OCDS), `mcp-enterprise-proc` (policy/budget/RFQ), `mcp-zavora-proc` / `mcp-zavora-supplier` (sandbox S2P/SRM). Pass `data.tenant_id` (e.g. `acme`). Recipes: [`coop-recipes`](crates/coop-recipes/src/lib.rs).

| `on` | Business question | MCP path |
|------|-------------------|----------|
| **`tenant.renewal_watch`** | Renewals → alternatives → RFQ? | Lindle renewals/contracts/obligations → Pipeworx coverage/tenders → enterprise policy/budget/`generate_rfq` → Zavora `rfq_create` |
| **`tenant.supplier_risk`** | Who is risky + market/SRM view? | Lindle suppliers/risk → enterprise `assess_supplier_risk`/`search_policy` → Zavora SRM `scorecard`/`find_item_sources` → Pipeworx `oc_tender_search` |
| **`tenant.concentration`** | Single-source + spend elsewhere? | Lindle concentration/risk → Pipeworx coverage/tenders/recent → enterprise `spend_by_category` → Zavora `spend_analysis` + `find_item_sources` |
| **`tenant.obligation_audit`** | Contracts/invoices vs policy/spend? | Lindle contracts/invoices/obligations/deps → enterprise `search_policy` → Zavora supplier list + spend + SRM list |
| `risk.renewal.market_scan` | **Risk & renewal market scan** | Lindle signals → Pipeworx coverage → tenders per risky supplier |

#### Risk & renewal market scan (`risk.renewal.market_scan`)

Short Lindle → Pipeworx demo for one tenant (`tenant_id`, e.g. `acme`). Lindle answers two questions: which suppliers are high risk, and which contracts are renewing. Pipeworx then looks up public tenders for those risky suppliers.

| Category | Hop | Agent / skill | What this hop does |
|----------|-----|---------------|--------------------|
| **Signal** | `1.signal.risk` | `mcp-lindle` / `top-risk-suppliers` | Rank the tenant’s high-risk suppliers. These names drive the later tender searches. |
| **Signal** | `1.signal.renewals` | `mcp-lindle` / `renewal-impact-analysis` | List contracts renewing in `days_ahead` and their impact. Kept in the run as context. |
| **Market** | `2.market.coverage` | `pipeworx` / `oc_coverage` | Check OCDS coverage once (countries, publishers, freshness) before searching. |
| **Market** | `3.market.tenders` | `pipeworx` / `oc_tender_search` | Foreach: one tender search per risky `supplier_name` from `1.signal.risk`. |

If a later hop has no `query` / `country` / `category`, Coop fills those from earlier Lindle rows: **supplier names** for tender/policy/risk `query`, **industry** only for spend `category`. A query the caller already set is kept. Renewal rows do **not** currently choose the tender searches.

**Engineering worth doing**

1. Use renewals in the tender step (risky **and** renewing), or drop the unused renewals hop.
2. Normalize hop ids later (`1.signal.risk` / `2.top_risk` / `3.risk` are the same Lindle skill).

```bash
# Example: renewal watch for tenant acme (Lindle → Pipeworx → enterprise → Zavora)
curl -sS -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer gateway-service-key' \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"renewal","method":"message/send","params":{
    "skill":"procurement.sequence",
    "target_agent":"procurement-orchestrator",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "on":"tenant.renewal_watch",
      "data":{"tenant_id":"acme","tenantId":"acme","days_ahead":90,"query":"procurement","limit":5}
    }}]}
  }}'
# Hop → MCP map: docker compose exec -T redis redis-cli HGET coop:result:renewal hops_json
```

Same shape for the other `tenant.*` events. Connect sinks first: `./scripts/connect-procurement-mcps.sh`.

**Orchestrator guards (P0)** — full truth + backlog + issue links: [PLAN_ORCHESTRATOR_TOOLS](docs/PLAN_ORCHESTRATOR_TOOLS.md) · GitHub [#46](https://github.com/PiotrZak/coop/issues/46)–[#61](https://github.com/PiotrZak/coop/issues/61).

Sequence honesty: hop `status` may be `ok` | `stubbed` | `error` | `awaiting_human` | `skipped` | `partial`; run includes `state` + `quality.summary`. Pass `"allow_stubs": false` to fail stub hops; writes without `allow_writes` stop at `awaiting_human` (Task `input_required`).
- MCP `isError` → hop `status: error`; run `ok: false` / `partial: true` + `failed_hops`
- Per-skill arg allowlists (e.g. Pipeworx `days_ahead` → `days`); missing required args fail before call
- `foreach` fan-out for `vendor-risk-analysis` / `contract-dependency-lookup` (cap 10)
- Write skills (`generate_rfq`, `rfq_create`, …) need `dry_run: true` or `allow_writes: true`
- Response includes `quality` summary; `coop_trust.tenant_id` prefers message tenant when principal is `shared`

### Contract pipeline (dry run)

```bash
curl -s -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer gateway-service-key' \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"1","method":"message/send","params":{
    "skill":"procurement.sequence",
    "target_agent":"procurement-orchestrator",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "dry_run":true,
      "on":"contract.pipeline.draft",
      "data":{"counterpartyA":"BuyerCo","counterpartyB":"VendorCo"}
    }}]}
  }}'
```

Recipes: [`coop-recipes`](crates/coop-recipes/src/lib.rs).

### RBAC

[`rbac.rs`](crates/coop-domain/src/rbac.rs) — `resource:verb` scopes; role presets (**Admin ≠ Act**).  
Demo keys: `operator-demo-key` (Operator), `reader-demo-key` (Reader), `gateway-service-key` (Service), `admin-demo-key` (Admin).

---

## Crates

| Crate | Role |
|-------|------|
| `coop-domain` | RBAC · Trust · A2A types · Fleet |
| `coop-registry` | Skill→route catalogs · skill→scope · `RegistryConfig` |
| `coop-recipes` | Shared hop tables (journey *what*) |
| `coop-identity` | AuthN (secret / OAuth2 / OIDC / mTLS) |
| `coop-store` | Redis hub store (auth · agents · fleets) |
| `coop-a2a` | Routing gateway + adapters (+ demo sequencer) |
| `coop-temporal` | Process — Temporal worker (ContractPipeline · PrePilot · Onboarding) |
| `coop-tests` | Tests |

**Target set:** `coop-domain` · `coop-registry` · `coop-recipes` · `coop-identity` · `coop-a2a` · `coop-store` · `coop-temporal` · `coop-tests`

Apache-2.0
