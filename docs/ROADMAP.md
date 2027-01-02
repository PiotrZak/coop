# Roadmap & Backlog

Single consolidated backlog across six workstreams (suggested seats: **A** = Hub + Temporal · **B** = LangGraph + Procurement · **C** = DevOps + Platform).

Design details live in: [ARCHITECTURE](./ARCHITECTURE.md) · [LANGGRAPH](./LANGGRAPH.md) · [LANGGRAPH_PLAN](./LANGGRAPH_PLAN.md) · [SECURITY_AND_DATA](./SECURITY_AND_DATA.md) · [WORKFLOWS](./WORKFLOWS.md) · [OPERATIONS](./OPERATIONS.md) · [MARKETING_SHARING](./MARKETING_SHARING.md).

---

## 1. Hub / Fleet

**Done:** Redis `schema=2` (`coop-store`, fleet edges, `fleet_grants`, `identity_revision`, `audit` stream, `results`/`runs` writes) · `COOP_REQUIRE_REDIS=1` · systems-only fleets · fleet CRUD (`POST/PATCH /fleets`, `PUT/DELETE …/members`, `If-Match`) · identity admin provisioning API · AuthZ membership checks · connect-first (no env agent/fleet seed) · `mcp-lindle` → `pipeworx` pipe · sequencer default off in prod.

- [ ] Optional: mint/return API key on `POST /agents/connect`
- [ ] Default outbound Lindle `tenantId` from `principal.tenant_id`
- [ ] Replace mock stdio MCP bridges (Kendrickjr / Zavora) with real HTTP bridges
- [x] Align unrouted hops — `capability.journey` `1.discover` routes to `exa` / `web_search_exa` (caller supplies `query`; replaces unrouted `mas` / `clutch.read`)
- [ ] Resolve `PROCESS` boundary: keep `temporal_fleet.rs` edge client in `coop-a2a` or extract to process service
- [ ] Finish identity/fleet edge cases: per-tenant JWT/mTLS enforcement, single-use write approval tokens, open-question decisions (service scope encoding, signal actor vs delegation, OIDC ACR threshold)

## 2. Temporal (*when* + pre-pilot)

**Done:** T1 compose stack · T3 `GateDecision` signal · T4 reminders/escalation/timeout · T5 `/fleets/{id}/runs*` HTTP · `PrePilotAnalysis` + `TenantOnboarding` (child handoff, seed tiers) · `TEMPORAL_API_KEY` + TLS client support.

- [ ] T2: live Lindle draft hops (currently dry-run only)
- [ ] T3: verify worker restart mid-`AwaitReviewDrafts` doesn't lose state
- [ ] Mark in-hub `procurement.sequence` demo/dev only; Temporal = prod waits
- [ ] Add `negotiate` + `close` phases inside `ContractPipeline`
- [ ] Implement `CapabilityJourney` as workflow #2
- [ ] Prod worker cutover to Temporal Cloud (see §5 DevOps)

## 3. LangGraph (*how*, `coop-graph` overlays)

Ownership: gateway authenticates and dispatches one skill. Redis stores graph definitions and `agent + skill` overlay bindings. `coop-graph` compiles and runs a bound overlay inside that hop. Lindle/MAS stay backends. Temporal is required for durable HITL waits. Redis is not a gate-resume store. Plan: [LANGGRAPH_PLAN.md](./LANGGRAPH_PLAN.md).

- [x] L1: Overlay runner, fill/override dispatch, Agent Card overlay skills, and G1 override on `agents-http` `contract.draft`/`contract.dpa` (native Agents templates + `draft.sections`; Agents fallback when runner is off)
- [ ] L2: DPA loads prior MSA for the same `contractId` via `contract.read`; flag mismatches
- [ ] L3: Optional clause interrupt (`needs_clause_review`) feeding Temporal phase gate
- [ ] L4: G2 (`lindle.negotiate`) + G3 (MAS risk/compliance options) as overlays, no auto-attach
- [ ] L5: Confirm `coop-temporal` still owns durable waits, timers, and `GateDecision` phase gates; overlays stay one hop

## 4. Procurement (pilot hops & flows)

**Done:** Lindle agent route catalog · MAS defaults · `procurement-orchestrator` + `on` events · fleet `procurement` · MCP honesty guards (see [WORKFLOWS.md §7](./WORKFLOWS.md)).

- [ ] SP-1: distinct `operator` principals A/B + scope matrix (A `contract.request`, B `contract.draft`)
- [ ] SP-2: live `contract.pipeline.draft` → `.negotiate` → `.close` demo (no `dry_run`)
- [ ] SP-3: live `capability.journey` slice → enter contract pipeline → readout
- [ ] SP-4: Lindle Contract Agent beyond stub (persist to Neo4j, validate `requestRef`, NDA + dates, negotiate term pack handoff)
- [ ] SP-5: hardening (no vendor secrets in Agent Cards, Langfuse spans, Invoice agent post-SP-4)
- [ ] Build `tenant.renewal_rfq` first slice through `human.approve_rfq_inputs` (name matching, `id_map`, `po_id = rfq_id` test; do **not** run `rfq_create`)
- [ ] Fix orchestrator/MCP tool defects (Issues [#46](https://github.com/PiotrZak/coop/issues/46)–[#61](https://github.com/PiotrZak/coop/issues/61)): Lindle `vendor-risk-analysis` JSON serializer, pagination, currency-aware totals, obligation buckets; Coop normalized envelope, country inheritance fix, OCDS scoping/cache *(fixed: `quality.skipped` accounting + catalog injection)*
- [ ] **Open decisions:** single caller vs per-hop re-auth · shared vs per-tenant hub · dual negotiate vs MAS-only · which pilot gates stay mandatory human (signature always human) · FX base currency · per-item vs per-proposal write approval

## 5. DevOps (prod cutover)

**Target:** GCP Cloud Run (`coop-a2a` + `coop-temporal-worker`) + **Temporal Cloud** + existing **Redis Cloud** (from Nick) + post-deploy `/agents/connect`.

- [ ] GCP project + `Terraform/` apply (APIs, GAR `coop-a2a`, Cloud Run, deployer SA, Secret Manager shells)
- [ ] Populate Secret Manager versions (`coop-redis-url`, `coop-secrets-kek`, `agents-internal-secret`, `coop-api-key`, `temporal-api-key`)
- [ ] GitHub vars/secrets (`GCP_PROJECT_ID`, `GAR_LOCATION`, `GCP_REGION`, `GCP_SA_KEY`, `TEMPORAL_*`, optional `SLACK_DEPLOY_WEBHOOK_URL`)
- [ ] Temporal Cloud: namespace (`gcp-europe-west3`), long-lived API key, enable `deploy_temporal_worker = true`, confirm Cloud Run worker polls
- [ ] Redis Cloud: obtain `rediss://` URL/ACL/egress from Nick, verify `COOP_REQUIRE_REDIS=1`
- [ ] First prod `deploy.yml` run → verify `/health`, `/ready`, `/.well-known/agent.json`, `/whoami`
- [ ] Post-deploy `POST /agents/connect` for prod Lindle (+ MAS/MCP) + end-to-end smoke

## 6. Platform (store · MCP integrations · observability)

### Result store
**Done:** Option A adopted (`coop:result:*` / `coop:run:*` in `coop-store`, hub + gateway write hooks, optional `COOP_RESULT_TTL_SECS`).
- [x] Read HTTP endpoints + AuthZ (`GET /results/{task_id}` needs `task:read`; `GET /runs/{workflow_id}` needs `fleet_run:read`). See [SECURITY_AND_DATA.md](./SECURITY_AND_DATA.md).
- [ ] Optional spike: [Redis Iris](https://redis.io/iris/) Agent Memory / Lens vs custom keys ([SECURITY_AND_DATA.md §4](./SECURITY_AND_DATA.md))

### Exa.ai MCP (`https://mcp.exa.ai/mcp`)
**Done:** connect-first `id=exa` via `POST /agents/connect` (`kind=mcp`, `auth_style=bearer`, empty secret allowed). Gateway does not boot-seed Exa. `EXA_MCP_URL` / `EXA_API_KEY` are connect-time only.
- [x] Reuse `McpClient`. POST to the registered `base_url` as the complete MCP endpoint, preserving any trailing slash.
- [x] Skills `web_search_exa` / `web_fetch_exa` use the default `task:execute` scope. All MCP connectors receive `X-Tenant-ID`.
- [x] Mock smoke (`smoke_mcp_exa`); live smoke stays `#[ignore]`.
- [x] `capability.journey` `1.discover` → `exa` / `web_search_exa`. Query comes from the caller (`steps["1.discover"].query` or shared `data.query`). Live `tools/list` schemas shape the args and require `query`.
- [ ] Per-supplier Discover fan-out — deferred: it would send vendor names to a third party.

### Stack Overflow MCP (`mcp.stackoverflow.com`)
**Deferred.** Login-gated beta for public developer Q&A. Not required for the current Coop demo: Lindle, procurement MCPs, and Exa already cover the knowledge path. Revisit after the hackathon if a later use needs Stack Overflow.
- Blocker if revived: Stack Exchange OAuth, 100 calls/day, attribution, and terms that restrict storing results.

### Langfuse observability
- **Done:** Optional Langfuse v4 OTEL spans for A2A, MCP, procurement hops, and HTTP 401/403 authorization denials; denial spans include only method, matched route template, and status ([OPERATIONS.md](./OPERATIONS.md)). Payloads are redacted; credentials and request headers are excluded.
- [ ] Align with Lindle/YCA patterns (or choose Redis Iris Lens as single auditor)

## 7. Open Agentic Web Submission & GTM Leftover

Aligned with `PiotrZak/Lindle-vault` (`Initiatives/Coop/Open Agentic Web Office Hour FAQ (2026-12-17).md` and `Coop — Brief for Piotr.md` §7).

### Pre-submit checklist (deadline **11 Jan 2027 16:00 UTC**, live **11–18 Jan**)
- [ ] Run conformance tests from `cognizant-ai-labs/agentic-web` (`conformance/`)
- [ ] Confirm the exact submitted URL serves `agent-manifest.json`
- [ ] Verify BYOK works with any OpenAI-compatible endpoint (Otari, OpenAI, Anthropic) and fallback demo mode returns HTTP 200
- [ ] Confirm visitor/judge LLM keys are sent straight from the browser to the provider/router and **never** to `coop-gateway`
- [ ] Add a labelled persona switch (e.g., requester vs. approver) so one judge can test two-role flows
- [ ] Highlight security & injection resistance (assurance/RBAC/fleet checks, Agent Customs guard) in the Devpost form
- [ ] Record a <2 minute video of the real working site (English subtitles if non-English audio)

### Post-submit leftover (not on hackathon critical path)
- [ ] **Marketing docs Claude/MCP sharing:** isolate on a `marketing-docs` fleet using least-privilege `Reader`/`Consultant` principals and enforce vault `share-with` exclusions ([MARKETING_SHARING.md](./MARKETING_SHARING.md))
- [ ] **GTM sandbox:** assessment (`/procurement-assessment`) + optional approximate scale counts → demo tenant slice → public Agent Card + time-boxed, skill-scoped API key → illustrative readout (`investigate` only; `negotiate` stays HITL or off; no real CLM/ERP uploads)
