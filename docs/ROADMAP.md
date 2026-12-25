# Roadmap & Backlog

Single consolidated backlog across six workstreams (suggested seats: **A** = Hub + Temporal · **B** = LangGraph + Procurement · **C** = DevOps + Platform).

Design details live in: [ARCHITECTURE](./ARCHITECTURE.md) · [SECURITY_AND_DATA](./SECURITY_AND_DATA.md) · [WORKFLOWS](./WORKFLOWS.md) · [OPERATIONS](./OPERATIONS.md).

---

## 1. Hub / Fleet

**Done:** Redis `schema=2` (`coop-store`, fleet edges, `fleet_grants`, `identity_revision`, `audit` stream, `results`/`runs` writes) · `COOP_REQUIRE_REDIS=1` · systems-only fleets · fleet CRUD (`POST/PATCH /fleets`, `PUT/DELETE …/members`, `If-Match`) · identity admin provisioning API · AuthZ membership checks · connect-first (no env agent/fleet seed) · `mcp-lindle` → `pipeworx` pipe · sequencer default off in prod.

- [ ] Optional: mint/return API key on `POST /agents/connect`
- [ ] Default outbound Lindle `tenantId` from `principal.tenant_id`
- [ ] Replace mock stdio MCP bridges (Kendrickjr / Zavora) with real HTTP bridges
- [ ] Align or drop unrouted hops (`clutch.read`, Exa Discover)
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

## 3. LangGraph (*how*, Coop crates)

- [ ] L1: G1 in Coop crates behind `contract.draft`/`contract.dpa` (ingest → band → templates → draft → check)
- [ ] L2: DPA state loads prior MSA; flag mismatches
- [ ] L3: Optional clause interrupt (`needs_clause_review`) feeding Temporal phase gate
- [ ] L4: G2 (`lindle.negotiate`) + G3 (MAS risk/compliance options)
- [ ] L5: Confirm `coop-temporal` still owns durable waits, timers, and `GateDecision` phase gates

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
- [ ] Read HTTP endpoints + AuthZ (`GET /results/{task_id}`, `GET /runs/{workflow_id}`)
- [ ] Optional spike: [Redis Iris](https://redis.io/iris/) Agent Memory / Lens vs custom keys ([SECURITY_AND_DATA.md §4](./SECURITY_AND_DATA.md))

### Exa.ai MCP (`https://mcp.exa.ai/mcp`)
Preferred design: reuse `McpClient` (`id: "exa"`, `web_search_exa` / `web_fetch_exa`, dedicated `EXA_MCP_URL` + `EXA_API_KEY`; no `agent_run` or Discover hop in v0).
- [ ] Add `AuthStyle::ApiKeyHeader` (`x-api-key`) in `coop-registry` / `coop-a2a`
- [ ] Wire `exa_from_env()` + skills on Agent Card + RBAC read scope (`*.read` / `tool:invoke`)
- [ ] Smoke test (mock MCP) + optional Discover hop later

### Stack Overflow MCP (`mcp.stackoverflow.com`)
Blocker: uses Stack Exchange OAuth (`npx mcp-remote`), 100 calls/day free tier. Prefer **Option A** (small OAuth-holding Streamable HTTP proxy) for spike; **Option B** (native OAuth + encrypted refresh in `coop-store`) if multiple OAuth MCPs appear. Tools: `so_search`, `get_content`.
- [ ] Spike OAuth call + choose A (proxy) vs B (native OAuth)
- [ ] Make `X-Tenant-ID` optional on MCP connector (Lindle-specific)
- [ ] Connect recipe + document CC BY-SA attribution & 100/day limit + mock test

### Langfuse observability
- **Done:** Optional Langfuse v4 OTEL spans for A2A, MCP, procurement hops, and HTTP 401/403 authorization denials; denial spans include only method, matched route template, and status ([OPERATIONS.md](./OPERATIONS.md)). Payloads are redacted; credentials and request headers are excluded.
- [ ] Align with Lindle/YCA patterns (or choose Redis Iris Lens as single auditor)
