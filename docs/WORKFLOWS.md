# Workflows & Procurement

Covers the **pilot operating model**, **10-stage procurement map**, **Temporal workflows** (`PrePilotAnalysis`, `TenantOnboarding`, `CapabilityJourney`, `ContractPipeline`), **LangGraph boundaries**, **MCP procurement backends**, **live & planned `procurement.sequence` flows**, and **orchestrator honesty guards**.

Hop recipes SoT: [`crates/coop-recipes/src/lib.rs`](../crates/coop-recipes/src/lib.rs) (re-exported by `coop-temporal::journey`).

---

## 1. Operating Model & Process Map

**Pilot goal:** ~$100k documented "found money" within ~30 days (Zero-Friction: read-only sources, no re-upload, tenant isolation). Coop brokers attributed, gated hops. Planned `coop-graph` runs Redis skill overlays inside one hop. Lindle owns insights/contracts/persist and current MSA/DPA templates. MAS remains a vote/negotiate/risk backend. Temporal owns durable waits.

| Layer | Question | Owner |
|-------|----------|-------|
| **What** | Which skills/stages run? | `coop-recipes` |
| **When** | Multi-day waits, retries, timers, gate audit | **Temporal** (`coop-temporal`) |
| **How** | In-hop overlay graphs | **`coop-graph`** Redis skill overlays on named agents |
| **Who** | Roster ACL | Coop **Fleet** |
| **Trust** | AuthN/Z + routing | Coop gateway |

**10-stage procurement cycle → Coop:**
- Stages 1–3 (*Need → Requisition → Approval*): upstream / ERP (outside Coop)
- Stages 4–5 (*Sourcing → RFQ/RFP & negotiate*): `capability.journey` (MAS + Lindle)
- Stage 6 (*Contract / PO*): `contract.pipeline.*` (draft → negotiate → close with human gates)
- Stages 7–9 (*Receipt → Supplier mgmt → Invoice/pay*): out of Zero-Friction pilot
- Stage 10 (*Analysis & improvement*): pilot readout + Lindle persist

**Non-negotiables:** In-hop draft payloads may pass through Coop; Lindle remains deal persist/source of truth · Coop does not store counterparties or contract aggregates · no write-back to customer ERP/CLM in pilot · counterparties A/B live on Lindle contracts only · only **two** deal workflows (`CapabilityJourney`, `ContractPipeline`), plus two −1→0 intake workflows (`PrePilotAnalysis`, `TenantOnboarding`).

---

## 2. Temporal Workflows (`coop-temporal`)

```mermaid
flowchart LR
  PP["PrePilotAnalysis\n(-1 intake)"] -->|child workflow\non approve| OB["TenantOnboarding\n(0 demo tenant)"]
  OB --> CJ["CapabilityJourney\n(workflow #2)"]
  CJ --> CP["ContractPipeline\n(workflow #1)"]
```

| Workflow | ID pattern (`queue: procurement`) | Status |
|----------|-----------------------------------|--------|
| **PrePilotAnalysis** | `proc:{fleetId}:prepilot:{runKey}` | Implemented (MVP) |
| **TenantOnboarding** | `proc:{fleetId}:onboard:{runKey}` | Implemented (MVP, also standalone for −1a) |
| **ContractPipeline** | `proc:{fleetId}:contract:{runKey}` | Draft + review gate scaffolded; negotiate/close later |
| **CapabilityJourney** | `proc:{fleetId}:capability:{runKey}` | Planned after ContractPipeline draft |

Worker authenticates to Coop over HTTP (`GET /fleets/{id}`, `POST /a2a` with Service key). Gate ACL = fleet membership (`allows_member`). Signal shape: `GateDecision { gateId, decision: approve|reject|changes, actor, comment? }`.

### PrePilotAnalysis → TenantOnboarding (−1 → 0)

- **Coop owns:** Temporal parent/child orchestration, gates, timers, fleet ACL, opaque JSON.
- **Lindle owns:** Question bank (`A1`–`A6` report, `B1`–`B8` interview), answer pack, synthesis, `OnboardingGrain` → FastAPI tenant + Neo4j seed (`data_confidence: "demo"`).
- **PrePilotAnalysis gates & timers:** `prepilot.collect_report` (2d/5d/14d) · `prepilot.collect_interview` (2d/5d/14d) · `prepilot.review_conclusion` (1d/3d/7d). On approve → `ExecuteChildWorkflow` `TenantOnboarding`.
- **TenantOnboarding:** skills `onboarding.provision` / `onboarding.status`; gate `onboard.review_tenant` (~7d).
- **Seed tiers (`seed_tier`):** `lite` (~10 suppliers / 8 contracts / 28 invoices + 1 pilot user, −1a default) · `standard` (~20 / 16 / 60 + 2 pilot users, kickoff default) · `full` (~30 / 24 / 90 + 3 pilot users, post-MVP). Pilot emails use `{seat}@{tenant_id}.pilot.lindle.dev`.

### ContractPipeline (`ContractPipelineInput`)

Stages inside **one** workflow:
- **`draft` (v1):** `contract.request` → `contract.draft` (MSA) → `contract.dpa` (DPA) → gate `human.review_drafts` (remind 2d / escalate 5d / timeout 14d → `TimedOut`). Input fields: `fleet_id`, `run_key`, `company`, `tenant_id`, `contract_id`, `package` (`DraftPackage`: `record_count`, `data_bytes`, `data_categories`, `counterparty_a`, `counterparty_b`, `purpose`, flattened extras), `data` overrides. `reject` stops; `changes` re-runs draft hops; `approve` advances.
- **`negotiate` (later):** `mas:negotiate.execute` → `agents-http:lindle.negotiate` → gate `human.approve_terms`.
- **`close` (later):** `mas:vote` (risk) → `mas:vote` (compliance) → gate `human.legal_approval` → gate `human.signature`.

CLI: `coop-temporal-worker` · `coop-temporal-start --fleet-id … --company …` · `coop-temporal-signal` (direct CLIs gated by `COOP_ALLOW_DIRECT_TEMPORAL=1`).

---

## 3. LangGraph Integration (planned overlays, `coop-graph`)

Graphs are Redis recipes. An overlay binds a graph to one named agent and one skill. `coop-gateway` authenticates and dispatches; if that binding applies, `coop-graph` runs the graph inside the hop. See [LANGGRAPH.md](./LANGGRAPH.md) and [LANGGRAPH_PLAN.md](./LANGGRAPH_PLAN.md).

- **G1 — Contract draft:** `agents-http` bindings for public `contract.draft` / `contract.dpa`, mode `override`. G1 calls native Agents template routes with overlay bypass, then adds `draft.sections`, consistency, and optional `clause_interrupt`. DPA loads the prior MSA for the same `contractId` via `contract.read`.
- **G2 — Negotiate brief:** later overlay behind `lindle.negotiate`.
- **G3 — Risk/compliance options:** later overlay behind MAS `negotiate.execute` / `vote`, or a fill overlay where MAS is missing.

Default overlay mode is `fill`: native skill still forwards unless the binding is `override`. Optional **clause interrupt** (`status: needs_clause_review`) is a successful hop payload that feeds the Temporal **phase gate**. Temporal remains required for durable waits, timers, and `GateDecision`. If the overlay runner is off, G1 falls back to current Agents routes. Redis stores graph definitions, overlay bindings, hop results, and run status.

---

## 4. Procurement MCP Backends

Coop's MCP adapter is **Streamable HTTP only**. Set `base_url` to the complete MCP endpoint; Coop sends requests to that URL exactly as registered. Connect stdio servers behind an HTTP bridge. On `POST /agents/connect`, Coop calls `tools/list` and saves skills to `coop:agent:{id}:skills`.

| Backend id | Role | Upstream | Key skills |
|------------|------|----------|------------|
| `mcp-lindle` | **Source** — tenant Neo4j graph (`X-Tenant-ID`) | `{AGENTS_SERVICE_URL}/mcp` | `list-all-suppliers`, `list-all-contracts`, `list-all-invoices`, `supplier-lookup`, `vendor-risk-analysis`, `top-risk-suppliers`, `renewal-impact-analysis`, `supplier-concentration-analysis`, `obligation-status-check`, `contract-dependency-lookup` |
| `pipeworx` | **Sink** — live OCDS (auth optional) | `https://gateway.pipeworx.io/open-contracting/mcp/` | `oc_coverage`, `oc_tender_search`, `oc_recent`, `oc_process_history` |
| `exa` | Public web search/fetch. | `https://mcp.exa.ai/mcp` | `web_search_exa`, `web_fetch_exa` |
| `mcp-enterprise-proc` | Sink — policy/RFQ/budget (bridged) | `kendrickjr/procurement-mcp-server` | `search_policy`, `assess_supplier_risk`, `check_budget_availability`, `generate_rfq`, `spend_by_category` |
| `mcp-zavora-proc` | Sink — S2P sandbox, 37 tools (bridged) | `zavora-ai/mcp-procurement` | `supplier_list`, `supplier_get`, `rfq_create`, `spend_analysis` |
| `mcp-zavora-supplier` | Sink — SRM sandbox, 34 tools (bridged) | `zavora-ai/mcp-supplier` | `list_suppliers`, `get_supplier`, `find_item_sources`, `scorecard` |

Never reuse bare id `mcp` for multiple servers.

**Local bridges & smokes:**
- `docker-compose.procurement-mcp.yml` runs mock Streamable-HTTP fronts ([`scripts/mock_mcp_http.py`](../scripts/mock_mcp_http.py)) on `:7801`–`:7803`. Replace with real stdio→HTTP bridges for live Zavora/Kendrickjr calls.
- One-shot local flow: `./scripts/up-procurement-mcp.sh` then `./scripts/run-capability-journey-acme.sh`.
- Manual connect: `./scripts/connect-procurement-mcps.sh` (set `MCP_ENTERPRISE_PROC_URL`, `MCP_ZAVORA_PROC_URL`, `MCP_ZAVORA_SUPPLIER_URL`).
- CI smokes (in-process mock): `cargo test -p coop-a2a --bin coop-gateway smoke_mcp`. Live Pipeworx and Exa stay `#[ignore]`.
- `1.discover` needs a caller query: `steps["1.discover"].query` (preferred) or shared `data.query`. Missing `query` fails the hop before Exa is called.

---

## 5. Live `procurement.sequence` Flow Catalog

Invoke via `POST /a2a` (`skill: "procurement.sequence"`, `target_agent: "procurement-orchestrator"`). Pass `data.tenant_id` for tenant flows; `dry_run: true` plans without calling MCPs. Write hops (`generate_rfq`, `rfq_create`) require `dry_run: true` or `allow_writes: true`.

| `on` event | Question | Hop summary |
|------------|----------|-------------|
| `risk.renewal.market_scan` | Risky/renewing suppliers with public tenders? | `1.signal.suppliers` (`list-all-suppliers`) → `1.signal.risk` (`top-risk-suppliers`) → `1.signal.renewals` (`renewal-impact-analysis`) → `2.market.coverage` (`oc_coverage`) → `3.market.tenders` (foreach `oc_tender_search`, cap 10) |
| `capability.journey` | Full capability path | Same 5 signal/market hops → `1.discover` (`exa` / `web_search_exa`; caller supplies `query`) → `2.analyze.*` (`investigate.execute`, `correlate.execute`, `finance.read`) → `3.decide` (`vote`) → `4.negotiate.*` (`negotiate.execute`, `lindle.negotiate`) → `5.act.contract_request` → `6.audit.runs` |
| `tenant.renewal_watch` | Renewals → alternatives → RFQ? | `renewal-impact-analysis` → `list-all-contracts` → `obligation-status-check` → `oc_coverage` → foreach `oc_tender_search` → `search_policy` → `check_budget_availability` → `generate_rfq` (write) → `rfq_create` (write) |
| `tenant.supplier_risk` | Risky suppliers + market/SRM? | `list-all-suppliers` → `top-risk-suppliers` → foreach `vendor-risk-analysis` → `assess_supplier_risk` → `search_policy` → `scorecard` → `find_item_sources` → foreach `oc_tender_search` |
| `tenant.concentration` | Single-source & spend elsewhere? | `list-all-suppliers` → `supplier-concentration-analysis` → `top-risk-suppliers` → `oc_coverage` → foreach `oc_tender_search` → `oc_recent` → `spend_by_category` → `spend_analysis` → `find_item_sources` |
| `tenant.obligation_audit` | Contracts/invoices vs policy/spend? | `list-all-contracts` → `list-all-invoices` → `obligation-status-check` → foreach `contract-dependency-lookup` → `search_policy` → `supplier_list` → `spend_analysis` → `list_suppliers` |
| `contract.pipeline.draft` | Request → draft → DPA → review | `contract.request` → `contract.draft` → `contract.dpa` → `human.review_drafts` |
| `contract.pipeline.negotiate` | Negotiate → approve terms | `mas:negotiate.execute` → `lindle.negotiate` → `human.approve_terms` |
| `contract.pipeline.close` | Votes → legal → signature | `mas:vote` ×2 → `human.legal_approval` → `human.signature` |

*(Alias: `capability.journey.basic` maps to `risk.renewal.market_scan`.)*

### Briefing & Pipeworx fallback rules

- `list-all-suppliers` ignores shared `limit` so the catalog isn't truncated.
- Briefing fills only empty schema-accepted args: `query` (supplier name), `country` (supplier → catalog match → dominant risk/renewal country; mapped to coverage names like `UR`→`Uruguay`), `industry`/`category`.
- Missing country skips (`missing_country`); uncovered country skips (`uncovered_country:…`). Unscoped Pipeworx searches time out.
- Search fallback: (1) full name + covered country → (2) short name (strip legal suffix like `Sp. z o.o.`, `GmbH`, `LLC`) → (3) `industry`/`category`. Empty success is still `status: ok`.

### Live evidence summary

- **`acme`:** Coverage has Uruguay; 7 unique suppliers searched Uruguay; full names missed, `Manufacturing` fallback returned 0 (Spanish publisher text).
- **`synthapse`:** Risk/renewal rows carry names only (Poland uncovered; `US` exists on unrelated catalog rows). Country-scope repair skips instead of timing out. Note: `oc_coverage` lists Germany, though `oc_tender_search` rejects `Germany`/`Poland`/`US`.

---

## 6. Planned Action Flows (Lindle finds, sinks act)

Five new events sit beside existing `tenant.*` scan journeys (first slice to build: **`tenant.renewal_rfq` through draft gate only — do not run `rfq_create`**):

| Event | Start in Lindle | Continue in sink |
|-------|-----------------|------------------|
| **`tenant.renewal_rfq`** | `renewal-impact-analysis` → `contract-dependency-lookup` → `vendor-risk-analysis` | `zavora-proc`: `supplier_list` → match → `human.approve_rfq_inputs` (later: `rfq_create` → `rfq_respond` → `rfq_compare` → `rfq_award`) |
| **`tenant.renewal_rfp`** | `renewal-impact-analysis` → `contract-dependency-lookup` | `pipeworx`: `oc_tender_search` → `enterprise-proc`: `recommend_procurement_method` → `generate_rfp` → `review_rfq_rfp_compliance` |
| **`tenant.risk_scar`** | `top-risk-suppliers` → `vendor-risk-analysis` | `zavora-supplier`: `list_suppliers` → `risk_profile` → `record_audit` → `raise_scar` → `update_scar` |
| **`tenant.subprocessor_contain`** | `subprocessor-blast-radius` → `contract-dependency-lookup` | `zavora-supplier`: `list_suppliers` → `assess_risk` → `raise_scar` → `set_supplier_status` |
| **`tenant.second_source`** | `supplier-concentration-analysis` → `n-tier-concentration` | `zavora-supplier`: `create_supplier` → `record_audit` → `set_qualification` → `create_rfq` |

**Shared handoff rules:**
1. Neither `supplier_list` nor `list_suppliers` filters by name — return `{ count, suppliers }` and match in Coop.
2. Reuse saved `{ tenant_id, server, lindle_name, sink_supplier_id }` from `data.id_map` / Redis; else case-insensitive exact match.
3. One match → use sink ID. Multiple → human gate with candidates. Zero → human gate asking whether to create (do **not** auto-create).
4. **Stop copying Lindle name into `supplier_id`** for Zavora hops (`skill_meta.rs`).
5. Never guess missing RFQ fields (`quantity`, `deadline`, `created_by`, budget, quotes, audit findings) — leave empty and list as questions.
6. **Payload quirks:** peel `{ suppliers: [...] }` in `mcp_payload.rs`; treat `contract-dependency-lookup` single-object `data` as one item; live Zavora `rfq_compare` expects **`po_id = rfq_id`** (not a PO id) — unit-test that mapping.
7. Requires live `mcp-procurement` HTTP bridge, not `scripts/mock_mcp_http.py`.

Schemas live in [`crates/coop-recipes/mcp-tool-schemas.json`](../crates/coop-recipes/mcp-tool-schemas.json).

---

## 7. Orchestrator Guards & Known Defects (Issues [#46](https://github.com/PiotrZak/coop/issues/46)–[#61](https://github.com/PiotrZak/coop/issues/61))

**Shipped in Coop:**
- MCP `isError` → hop `status: error`, run `ok: false`/`partial: true`, `failed_hops`
- Per-skill arg allowlists (`skill_meta.rs`); missing required args fail pre-call
- `foreach` fan-out (cap 10) + circuit breaker (2 identical errors → skip remainder)
- Write skills gated → `awaiting_human` (A2A Task `InputRequired`)
- Stubs marked `status: stubbed` (never `ok`); `allow_stubs` flag (default `true` in dev)
- Run `state` (`completed` / `completed_with_warnings` / `partial` / `failed` / `awaiting_human`) + `quality` summary + `coop_trust.tenant_id` preferring message tenant when principal is `shared`

**Key open defects & planned fixes:**
- **Lindle (#51–#56):** `vendor-risk-analysis` crashes (`VendorRiskProfile` not JSON-serializable — P0); `list-all-*` capped at 5 without pagination/cursor; mixed-currency totals summed (`USD` + `PLN`); expired-but-active statuses; obligation false negatives.
- **Coop (#46–#50, #57–#61):** normalized hop envelope + `findings[]`; single-use `approval_token` + proposal hash on writes; don't inherit country from unrelated catalog rows; per-tenant JWT/mTLS assurance enforcement; OCDS opt-in + `oc_coverage` cache; align repeated hop ids (`1.signal.risk` / `2.top_risk` / `3.risk`). *(Fixed: skipped hops now count accurately in `quality.skipped` instead of inflating `real`/`failed`, and `ProcurementOrchestrator` accepts any injected `RecipeCatalog` and emits `domain`/`category`.)*
- **Issue links:** [#46](https://github.com/PiotrZak/coop/issues/46) errors · [#47](https://github.com/PiotrZak/coop/issues/47) args · [#48](https://github.com/PiotrZak/coop/issues/48) foreach · [#49](https://github.com/PiotrZak/coop/issues/49) write gate · [#50](https://github.com/PiotrZak/coop/issues/50) tenant trust · [#51](https://github.com/PiotrZak/coop/issues/51) pagination · [#52](https://github.com/PiotrZak/coop/issues/52) risk=1.0 · [#53](https://github.com/PiotrZak/coop/issues/53) supplier links · [#54](https://github.com/PiotrZak/coop/issues/54) currency · [#55](https://github.com/PiotrZak/coop/issues/55) statuses · [#56](https://github.com/PiotrZak/coop/issues/56) obligations · [#57](https://github.com/PiotrZak/coop/issues/57) stubs · [#58](https://github.com/PiotrZak/coop/issues/58) OCDS · [#59](https://github.com/PiotrZak/coop/issues/59) hop IDs · [#60](https://github.com/PiotrZak/coop/issues/60) data class · [#61](https://github.com/PiotrZak/coop/issues/61) quality report.

**Target baseline to beat (`synth2`):** `risk.renewal.market_scan` (6 real, 0 stub) · `renewal_watch` (5 real, 2 stub, 2 awaiting approval) · `supplier_risk` (3 real, 4 stub, 5× Lindle serialize error) · `concentration` (6 real, 3 stub) · `obligation_audit` (4 real, 4 stub).
