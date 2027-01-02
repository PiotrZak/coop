# Coop

**Coop** is a generic **Agent-to-Agent (A2A) auth hub**: callers authenticate here, Coop enforces identity, assurance, RBAC, and fleet membership, and routes one skill to a registered backend adapter (`agents-http` → Lindle, `mas`, `mcp`, or peers).

**Ownership rule:** Auth, roster, and one-skill routing live in Coop. Durable *when*/human gates live in Temporal (`coop-temporal`). Deal truth and counterparties stay in Lindle. In-hop draft payloads may pass through Coop; Coop does not persist counterparties or contract aggregates.

## Documentation

| Category | Doc | Covers |
|----------|-----|--------|
| **Architecture** | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Bounded contexts, crate map, request flow, skill catalogs |
| **API** | [docs/API.md](docs/API.md) | HTTP endpoints, `/a2a`, `/fleets*`, `/identity/*`, `/results/*` |
| **LangGraph & HITL** | [docs/LANGGRAPH.md](docs/LANGGRAPH.md) | Redis skill overlays, `coop-graph` runner, Temporal `GateDecision` waits, approver identity |
| **LangGraph plan** | [docs/LANGGRAPH_PLAN.md](docs/LANGGRAPH_PLAN.md) | Overlay implementation phases and verification checklist |
| **LangGraph test** | [docs/LANGGRAPH_TEST.md](docs/LANGGRAPH_TEST.md) | How to run L1 overlay tests and a live G1 `contract.draft` hop |
| **Security & Data** | [docs/SECURITY_AND_DATA.md](docs/SECURITY_AND_DATA.md) | Identity, assurance vs authority, provisioning API, fleets, Redis `schema=2` |
| **Workflows & Procurement** | [docs/WORKFLOWS.md](docs/WORKFLOWS.md) | Operating model, Temporal workflows, MCP backends, recipe flows |
| **Operations** | [docs/OPERATIONS.md](docs/OPERATIONS.md) | Env vars, connect-first curls, health probes, GCP/Cloud Run, Temporal Cloud, CI/CD |
| **Marketing Docs Sharing** | [docs/MARKETING_SHARING.md](docs/MARKETING_SHARING.md) | Sharing a Claude-backed MCP endpoint for `Lindle-vault` marketing docs (BYOK) |
| **Roadmap** | [docs/ROADMAP.md](docs/ROADMAP.md) | Backlog across workstreams & Open Agentic Web checklist |

---

## Architecture

### System overview

```mermaid
flowchart LR
  subgraph callers ["Callers"]
    OP["Operator / Lindle / UI"]
    TW["coop-temporal worker\n(Process BC)"]
  end

  subgraph hub ["coop-gateway (Routing BC)"]
    CARD["GET /.well-known/agent.json"]
    API["POST /a2a · /agents/connect\n/fleets* · /identity/*\nGET /health · /ready · /whoami"]
    GATE["Identity · Assurance\nRBAC · Fleet ACL"]
  end

  subgraph backends ["Registered Backends (connect-first)"]
    L["agents-http → Lindle\n(prepilot · onboard · contract)"]
    M["mas → MultiAgentSystem"]
    ML["mcp-lindle\n(tenant Neo4j graph)"]
    EXA["exa → mcp.exa.ai\n(web_search_exa · web_fetch_exa)"]
    MCP["Other MCPs\n(pipeworx · enterprise-proc · zavora)"]
  end

  REDIS[("Redis hub store\nschema=2\n(hybrid run folders)")]
  TC[("Temporal Server /\nTemporal Cloud")]

  OP -->|"JWT / API key / mTLS"| API
  TW -->|"HTTP /a2a · GET /fleets\n(Service key / JWT)"| API
  TW <--> TC
  API --> GATE
  GATE --> L
  GATE --> M
  GATE --> ML
  GATE --> EXA
  GATE --> MCP
  REDIS <-->|"auth · fleets · agents\ncoop:run:* · coop:result:* · audit"| GATE
  CARD -.-> API
```

### Bounded contexts

| BC | Responsibility | Crates |
|----|----------------|--------|
| **Identity** | AuthN (mTLS / HS256 JWT / API key), `Principal`, `Role`, `Scope`, `AssuranceLevel` | `coop-identity`, `coop-store` auth |
| **Registry** | Agents, connect-first roster, systems-only fleets, skill→route & skill→scope catalogs | `coop-registry`, `coop-store` agents/fleets |
| **Routing** | `coop-gateway`: membership AuthZ, one-skill dispatch, thin adapters | `coop-a2a` |
| **Process** | Temporal workflows, durable waits, human gates, timers | `coop-temporal` |
| **Shared kernels** | Pure domain types (`auth`, `fleet`, `a2a`) & procurement hop recipes | `coop-domain`, `coop-recipes` |
| **Reasoning** *(planned)* | Redis skill overlays run in `coop-graph` inside one skill hop; Lindle/MAS stay backends | `coop-graph` |

### AuthN / AuthZ pipeline

Every protected call evaluates the same gate at the operation boundary:

```mermaid
flowchart LR
  REQ["Authorization: Bearer\nor X-API-Key"] --> AUTHN["1. AuthN\nmTLS → JWT → API key"]
  AUTHN --> ID["2. Identity\nprincipal + agent map"]
  ID --> ASSUR["3. Assurance\nfrom proof only\n(Low / Medium / High)"]
  ASSUR --> PERM["4. Permission\nscope ∧ min assurance\n(Admin bypasses min)"]
  PERM --> FLEET["5. Fleet ACL\nactive co-members\nor fleet_grants"]
  FLEET --> DISP["6. Dispatch\nadapter hop"]
  DISP --> OUT["7. Audit STREAM\n+ coop:run:* / coop:result:*"]
```

- **Proof never grants authority:** `SharedSecret` stays `Low` assurance; `OAuth2` / `OpenIdConnect` HS256 JWT grants `Medium`; `mTLS` grants `High`.
- **Fail closed:** Disabled principal, revoked credential, suspended fleet/member, or Redis outage (when `COOP_REQUIRE_REDIS=1`) denies immediately.
- **Actionable 403s:** `assurance_insufficient` responses include `scope`, `actual_assurance`, `required_assurance`, and `hint`.

### Temporal journey spine

```mermaid
flowchart LR
  PP["PrePilotAnalysis\n(prepilot.plan → ask → synthesize)"] -->|"child workflow\non approve / auto_approve"| OB["TenantOnboarding\n(onboarding.provision\n300s timeout, no heartbeat)"]
  OB --> CP["ContractPipeline\n(contract.request → draft → dpa\n→ human.review_drafts)"]
```

- `PrePilotAnalysis` and `TenantOnboarding` are live in production (`300s` HTTP/activity timeouts aligned across Temporal, `coop-temporal`, Cloud Run `coop-a2a`, `coop-a2a` `shared_http()`, and `lindle-backend-agents`, with unused `heartbeat_timeout` removed).
- `ContractPipeline` executes `contract.request` → `contract.draft` → `contract.dpa` directly on `agents-http` via `invoke_skill` (no retired `procurement-orchestrator`), tags every hop with `workflow_id`, and waits at `human.review_drafts`.

### Redis persistence layout (`schema=2`)

Workflow calls carrying `workflow_id` / `run_id` group **all** steps into **one folder (2 keys total)** with zero `coop:result:*` duplication. Step keys are prefixed with a 13-digit millisecond timestamp so Redis Insight displays them chronologically:

```mermaid
flowchart TB
  subgraph run ["Workflow Run Folder (2 keys total)"]
    RH["coop:run:{fleet}:{tenant}:{suffix}\nHASH: workflow_id · workflow_name\nfleet_id · tenant_id · status\nlast_agent · last_backend · updated_at"]
    RS["coop:run:{fleet}:{tenant}:{suffix}:steps\nHASH: {ts:013}:{skill}:{task_id}\n→ full StoredResult JSON incl. backend_kind & artifact"]
  end

  subgraph life ["Lifecycle Snapshot"]
    SR["coop:run:{workflow_id}\nSTRING: StoredRun JSON (GET /runs/{id})"]
  end

  subgraph standalone ["Standalone /a2a Call (no workflow_id)"]
    SM["coop:result:{task_id}\nHASH: metadata (status · skill · target_agent · backend_kind)"]
    SA["coop:result:{task_id}:artifact\nSTRING: raw unescaped JSON"]
    SH["coop:result:{task_id}:hops\nSTRING: optional compact hops JSON"]
  end

  RH --- RS
  SM --- SA
  SM -.-> SH
```

- Redundant `proc:{fleet}:` prefixes are stripped automatically from `workflow_id` inside `coop_store::keys::run_folder()`.
- `workflow_name` is inferred with zero allocation for `proc:*:{contract|onboard|prepilot}:*`.
- Full schema reference: **[crates/coop-store/README.md](crates/coop-store/README.md)**.

### `coop-recipes` (Clean Architecture)

Hop definitions (*what*, not *when*) are organized into 4 minimal layers (10 `src/*.rs` files + `tests/recipes.rs`):

```mermaid
flowchart TB
  FAC["src/lib.rs\nPublic facade & default procurement helpers"]
  PROC["src/procurement/\nmod.rs (agents · events · rules · PROCUREMENT_RECIPES)\nrecipes.rs (hop builders using exa / web_search_exa)"]
  APP["src/application/\nmod.rs (StaticCatalog · SequenceResolver · parse_hops)\nbriefing.rs (BriefingEngine)"]
  DOM["src/domain/\noutcome.rs · schema.rs · sequence.rs"]
  INF["src/infrastructure.rs\nMCP payload extraction/classification & country/suffix tables"]

  FAC --> PROC & APP & DOM & INF
  PROC --> APP & DOM
  APP --> DOM & INF
  INF --> DOM
```

| Category | Events | Key flow |
|----------|--------|----------|
| **Signals** | `risk.renewal.market_scan` | `mcp-lindle` signals → `foreach` `exa` / `web_search_exa` |
| **Capability** | `capability.journey` | Signals + per-supplier `exa` → `agents-http` / `mas` analysis → audit |
| **Tenant scenarios** | `tenant.renewal_watch`, `tenant.supplier_risk`, `tenant.concentration`, `tenant.obligation_audit` | Multi-MCP pull from `mcp-lindle` → `exa` / `enterprise-proc` / `zavora` |
| **Contract pipeline** | `contract.pipeline.draft` → `contract.pipeline.negotiate` → `contract.pipeline.close` | Sequential draft/negotiate/close stages + human gates |

Full per-flow reference: **[crates/coop-recipes/README.md](crates/coop-recipes/README.md)**.

---

## Quick start

### Docker (Coop + Redis + Temporal + worker)

```bash
./scripts/up.sh          # Redis + coop-gateway :7090 + Temporal :7233 / UI :8088 + worker
./scripts/demo-draft.sh  # ContractPipeline draft → human review gate
./scripts/down.sh
```

```bash
curl -s http://127.0.0.1:7090/health   # liveness
curl -s http://127.0.0.1:7090/ready    # Redis · Temporal · agents · MCP connectors (503 if degraded)
```

### Local cargo

```bash
cargo run -p coop-a2a --bin coop-gateway   # http://127.0.0.1:7090/
```

### Connect backends (runtime)

Gateway boots with **empty** backends; connect adapters at runtime via `POST /agents/connect` (requires `agent:register` + `High` assurance, or `Admin`, or local `COOP_DEV_ASSURANCE_RELAX=1`).

Demo keys (local only, seeded into empty Redis): `admin-demo-key` (Admin), `gateway-service-key` (Service), `operator-demo-key` (Operator), `reader-demo-key` (Reader).

```bash
# 1. Create fleet
curl -sS -X POST http://127.0.0.1:7090/fleets \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"id":"procurement","name":"ProcureIQ"}'

# 2. Register Lindle agents backend onto fleet
curl -sS -X POST http://127.0.0.1:7090/agents/connect \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"kind":"agents_http","id":"agents-http","base_url":"http://host.docker.internal:8080","auth_secret":"…","fleet_id":"procurement"}'

# 3. Register Exa MCP (empty auth_secret uses keyless rate limit; EXA_API_KEY recommended)
curl -sS -X POST http://127.0.0.1:7090/agents/connect \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"kind":"mcp","id":"exa","base_url":"https://mcp.exa.ai/mcp","auth_secret":"'"${EXA_API_KEY:-}"'","auth_style":"bearer","fleet_id":"procurement","skills":["web_search_exa","web_fetch_exa"]}'
```

### Procurement MCPs

| Backend id | Role | Upstream |
|------------|------|----------|
| `mcp-lindle` | **Source** — tenant Neo4j graph (`X-Tenant-ID`) | `{AGENTS_SERVICE_URL}/mcp/` |
| `exa` | **Search** — public web research (`web_search_exa`, `web_fetch_exa`) | `https://mcp.exa.ai/mcp` |
| `pipeworx` | Optional OCDS public procurement MCP | `https://gateway.pipeworx.io/open-contracting/mcp/` |
| `mcp-enterprise-proc` | Policy / RFQ / budget (bridged) | `kendrickjr/procurement-mcp-server` |
| `mcp-zavora-proc` | S2P sandbox (bridged) | `zavora-ai/mcp-procurement` |
| `mcp-zavora-supplier` | SRM sandbox (bridged) | `zavora-ai/mcp-supplier` |

### Example: Run `ContractPipeline` + grouped `mcp-lindle` / `exa` calls

```bash
# Start ContractPipeline in Temporal (hops group automatically under coop:run:procurement:nvidia:contract:draft-1)
curl -sS -X POST http://127.0.0.1:7090/fleets/procurement/runs \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"workflow":"ContractPipeline","company":"Acme","tenant_id":"nvidia","run_key":"draft-1"}'

# Group direct /a2a calls (e.g. mcp-lindle + exa) under one Redis folder via workflow_id
curl -sS -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"risk-1","method":"message/send","params":{
    "skill":"top-risk-suppliers","target_agent":"mcp-lindle",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "fleetId":"procurement","tenant_id":"nvidia","workflow_id":"nvidia-risk-1"
    }}]}
  }}'
# Inspect grouped folder & chronological step keys:
# docker exec coop-redis-1 redis-cli HGETALL coop:run:procurement:nvidia:nvidia-risk-1
# docker exec coop-redis-1 redis-cli HKEYS coop:run:procurement:nvidia:nvidia-risk-1:steps | sort
```

---

## Key environment & deployment

| Area | Local (`./scripts/up.sh`) | Production (GCP) |
|------|---------------------------|------------------|
| Gateway | `127.0.0.1:7090` | Cloud Run `coop-a2a` (`--timeout=300`) |
| Temporal | Compose `:7233` / UI `:8088` | **Temporal Cloud** (`TEMPORAL_API_KEY` + TLS) |
| Worker | Compose `temporal-worker` | Cloud Run `coop-temporal-worker` |
| Redis | Compose Redis | Managed **Redis Cloud** (`COOP_REQUIRE_REDIS=1`) |

Key env vars:
- **Store / Secrets:** `COOP_REDIS_URL`, `COOP_SECRETS_KEK`, `COOP_REQUIRE_REDIS`, `COOP_RESULT_TTL_SECS`
- **JWT AuthN (optional, `Medium` assurance):** `COOP_JWT_ISSUER`, `COOP_JWT_AUDIENCE`, `COOP_JWT_HS256_SECRET` (set all three)
- **Dev only (keep off in prod):** `COOP_DEV_ASSURANCE_RELAX`, `COOP_DEV_OPEN_FLEETS`

Full reference: **[docs/OPERATIONS.md](docs/OPERATIONS.md)**.

---

## Workspace crates

| Crate | README | Role |
|-------|--------|------|
| `coop-domain` | [README](crates/coop-domain/README.md) | Pure domain kernel (`auth.rs`, `fleet.rs`, `a2a.rs`) |
| `coop-registry` | [README](crates/coop-registry/README.md) | Registry BC — skill→route catalogs, skill→scope, `RegistryConfig` |
| `coop-recipes` | [README](crates/coop-recipes/README.md) | Hop recipes (`domain/`, `application/`, `infrastructure.rs`, `procurement/`) |
| `coop-identity` | [README](crates/coop-identity/README.md) | Identity BC — AuthN (mTLS / HS256 JWT / API key) |
| `coop-store` | [README](crates/coop-store/README.md) | Redis `schema=2` store — auth, agents, fleets, hybrid run folders, audit stream |
| `coop-a2a` | [README](crates/coop-a2a/README.md) | Routing BC — `coop-gateway`, `hub/`, `http/`, adapters (`agents-http`, `mas`, `mcp`, peers) |
| `coop-temporal` | [README](crates/coop-temporal/README.md) | Process BC — worker (`PrePilotAnalysis`, `TenantOnboarding`, `ContractPipeline`) + CLIs |
| `coop-tests` | — | Integration & security-invariant tests |

---

## Open Agentic Web & Vault Alignment

- **Hackathon submission:** **11 Jan 2027 16:00 UTC** (keep the live site up **11–18 Jan** minimum; see [docs/ROADMAP.md §7](docs/ROADMAP.md#7-open-agentic-web-submission--gtm-leftover)).
- **Shared strategy vault:** `PiotrZak/Lindle-vault` (`Initiatives/Coop/` and `Initiatives/Marketing/`).
- **BYOK API key rule:** Keep server keys on the server only; visitor/judge LLM keys (Anthropic/Claude, OpenAI, Otari) stay in the browser (`crates/coop-a2a/static/runtime/byok.js`) and go directly to the provider/router—never to `coop-gateway`.
- **Sharing a Claude instance for marketing docs:** See [docs/MARKETING_SHARING.md](docs/MARKETING_SHARING.md).

## Testing

```bash
cargo fmt --all -- --check
cargo test -p coop-domain --all-features
cargo test -p coop-recipes --all-features
cargo test -p coop-store
cargo test -p coop-temporal --all-features
cargo test -p coop-a2a http::results::tests
```

Apache-2.0
