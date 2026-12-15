# Coop

A2A **auth hub**: callers authenticate here; Coop routes one skill to a registered adapter. Four internal bounded contexts — **Identity · Registry · Routing · Process** — see [docs/BOUNDED_CONTEXTS.md](docs/BOUNDED_CONTEXTS.md).

```text
agent-a / agent-b ──┐
service / Temporal ─┼──► coop-gateway ──► agents-http · mas · …
                    │      AuthN + membership + RBAC
                    │      GET /fleets  (roster only)
```

**Architecture:** [BOUNDED_CONTEXTS](docs/BOUNDED_CONTEXTS.md) · [ARCHITECTURE](docs/ARCHITECTURE.md) · [PROCESS](docs/PROCESS.md) · [ENV](docs/ENV.md) · [STORE](docs/STORE.md) · [FLEET](docs/FLEET.md) · [COOP5_AGENTS](docs/COOP5_AGENTS.md)

Also: [ORCHESTRATOR.md](docs/ORCHESTRATOR.md) · [FLEET.md](docs/FLEET.md) · [TODO_ARCHITECTURE.md](docs/TODO_ARCHITECTURE.md) (**6 workstreams**, 2 per person) · [TODO_TEMPORAL.md](docs/TODO_TEMPORAL.md) · [TODO_LANGGRAPH.md](docs/TODO_LANGGRAPH.md) · [TODO_PROCUREMENT.md](docs/TODO_PROCUREMENT.md) · [TODO_DEVOPS.md](docs/TODO_DEVOPS.md) · [TODO_PLATFORM.md](docs/TODO_PLATFORM.md) · [PROCUREMENT_PROCESS.md](docs/PROCUREMENT_PROCESS.md) · [PLAN_PREPILOT.md](docs/PLAN_PREPILOT.md) · [PLAN_TEMPORAL.md](docs/PLAN_TEMPORAL.md) · [PLAN_LANGGRAPH.md](docs/PLAN_LANGGRAPH.md) · [DEPLOY.md](docs/DEPLOY.md) · [PLAN_EXA.md](docs/PLAN_EXA.md) · [crates/coop-temporal/](crates/coop-temporal/) (Temporal ContractPipeline draft, Rust)

## Architecture reconciliation

Treat the product like a controller: **observe current → diff vs desired → reconcile → re-observe**.

```text
        ┌─────────────────────────────────────────┐
        ▼                                         │
   observe current ──► diff vs desired ──► act ───┘
```

### Current state (observed)

| Area | Today |
|------|--------|
| Hub | AuthN · trust · RBAC · Agent Card · `POST /a2a` · `POST /agents/connect` · `GET /fleets` |
| Adapters | `agents-http` (Lindle) · `mas` · MCP · peers · in-hub `procurement-orchestrator` |
| Orchestration | **Two paths** for the same [`journey.rs`](crates/coop-application/src/journey.rs) recipes: in-hub `procurement.sequence` (demo) **and** Temporal ContractPipeline draft+gate |
| Registry | Redis Iris for durable auth, agents and fleets; env + in-memory fallback for local demos |
| Temporal | Local compose = Postgres + server + UI + worker; Cloud = hosted persistence (no local DB) |
| Deal truth | Lindle only (contracts, PDFs, counterparties) |
| Plans only | Exa MCP, LangGraph (in Lindle/MAS), Langfuse, Temporal negotiate/close + CapabilityJourney |

### Desired state (fundamentals)

Coop must only:

1. **Know who** is calling — AuthN + trust + RBAC  
2. **Know who may speak / who is invoked** — durable registry (Iris) + fleet roster  
3. **Route one skill** to the right backend securely  

Durable multi-day waits, retries, and gate history belong to **Temporal** (sibling worker → Coop). LLM reasoning stays in Lindle/MAS. Coop does **not** own RFQ/contract aggregates.

```text
speakers / UI ──────────────► coop-gateway ──► Lindle · MAS · MCP
                                  │
                                  └── Iris (Redis)   principals · agents · fleets

Temporal Cloud ──► worker ──► coop-gateway     (Service key; hops via /a2a)
```

| Keep | Demote / defer |
|------|----------------|
| Gateway + AuthN/Z + fleets | Dual prod orchestration (pick Temporal) |
| Iris as prod SoT for hub config | Env/memory as prod registry |
| Thin HTTP / MCP adapters | In-hub sequencer as production waiter |
| Temporal Cloud in prod | Local Postgres unless self-hosting Temporal |
| LangGraph inside Lindle/MAS | LangGraph (or any LLM graph) inside `coop-gateway` |
| Cloud Run + Actions deploy | Prod dependency on local compose |
| Sequencer for **demo / dry_run** | Exa / Langfuse / extra Temporal journeys until draft+gate is proven |

### Reconcile (converge current → desired)

1. Use **Iris** in production (`COOP_REQUIRE_REDIS=1`); env only seeds empty Redis once.
2. Keep **Temporal** as the production orchestrator; mark in-hub `procurement.sequence` as demo/dev only — do not grow negotiate/close in both places.  
3. Prod Temporal → **Cloud** (drop local `postgresql` / Temporal server); keep compose for local demos.  
4. Ship **LangGraph** hop reasoning in Lindle/MAS only — [TODO_LANGGRAPH.md](docs/TODO_LANGGRAPH.md).  
5. Finish **DevOps** prod path — [TODO_DEVOPS.md](docs/TODO_DEVOPS.md).  
6. Align or drop journey hops that have no adapter route yet (`clutch.read`, Exa Discover).  
7. Spine docs from this README + [ARCHITECTURE.md](docs/ARCHITECTURE.md); **six** workstreams (2 each) — [TODO_ARCHITECTURE.md](docs/TODO_ARCHITECTURE.md).

**Merged crate set (target):** `coop-domain` · `coop-application` · `coop-identity` · `coop-a2a` · `coop-store` · `coop-temporal` · `coop-tests`

### Fleet composition (Lindle + optional MAS / MCP)

One fleet per **company / pilot**, not per backend. Lindle (`agents-http`) is the primary `system`; add `mas` and/or `mcp` on the **same** fleet when they support that journey. Register backends at runtime with `POST /agents/connect` (or optional env seed). MCP bound with `fleet_id` / `for_agent` is advertised on the Agent Card (`capabilities.extensions`). Details: [FLEET.md](docs/FLEET.md) · [ENV.md](docs/ENV.md).

## Exa.ai (planned)

Web search/fetch as a **system** backend via existing MCP adapter → `https://mcp.exa.ai/mcp`. Coop brokers; Lindle stays deal truth. Needs `x-api-key` auth style + dedicated `exa` env/fleet id — see [docs/PLAN_EXA.md](docs/PLAN_EXA.md).

## Procurement journeys

For the capability and contract journeys: `procurement.sequence` → `target_agent: procurement-orchestrator`.  
Open a stage with `on` (hop tables match [TODO_PROCUREMENT.md](docs/TODO_PROCUREMENT.md) / [`journey.rs`](crates/coop-application/src/journey.rs)).

### Pre-pilot Analysis (planned Temporal in Coop)

Orchestration in Coop Temporal; questions + Lindle-fit conclusion in Lindle. See [docs/PLAN_PREPILOT.md](docs/PLAN_PREPILOT.md) · [Lindle PLAN_PREPILOT](../Lindle/docs/plan(todo)/PLAN_PREPILOT.md). Runs **before** capability / contract.

### Capability journey (first signals)

```json
{ "on": "capability.journey", "dry_run": true, "data": { } }
```

Runs Discover → Analyze → Decide → Negotiate → Act → Audit in one go (no mid-run human gate).

### Contract pipeline (draft → negotiate → close)

Human gates stop the run; response includes `next`. Continue with that event after approval.

```text
contract.pipeline.draft       → request → draft → dpa → «review_drafts»
        └─ next ────────────► contract.pipeline.negotiate → … → «approve_terms»
        └─ next ────────────► contract.pipeline.close → votes → «legal» → «signature»
```

```bash
# Draft stage (dry run)
curl -s -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer agent-a-demo-key' \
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

Optional: `"sequence":[…]` injects extra hops after a stage, or stands alone as a fully custom run.  
Recipes: [`journey.rs`](crates/coop-application/src/journey.rs).

## RBAC

[`rbac.rs`](crates/coop-domain/src/rbac.rs) — `resource:verb` scopes; role presets (**Admin ≠ Act**).

Skill → scope: `*.read` / `*.consult` / `peer.message`→`tool:invoke` / else→`task:execute`.

Demo keys: `agent-a-demo-key` / `agent-b-demo-key` (Operator), `reader-demo-key` (Reader), `gateway-service-key` (Service).

## Run (Docker — Coop + Temporal)

```bash
./scripts/up.sh          # Redis + coop-gateway :7090 + Temporal :7233 / UI :8088 + worker
./scripts/demo-draft.sh  # ContractPipeline draft → approve gate
./scripts/down.sh
```

Defaults use local Redis, a development-only encryption key, an agents stub, and `COOP_DRY_RUN=1`. Redis and Temporal data persist across restarts. See [docs/STORE.md](docs/STORE.md) for Redis configuration. Env upstreams are optional — connect after boot (see below).

## Run (local cargo)

```bash
# optional env seed — or connect at runtime (preferred for deploy)
# export AGENTS_SERVICE_URL=… AGENTS_INTERNAL_SECRET=…
# optional local Redis: COOP_REDIS_URL=redis://127.0.0.1:6379/0 COOP_SECRETS_KEK=…
# optional: MAS_BASE_URL=…  COOP_MCP_URL=…  COOP_FLEETS_JSON='[…]'

cargo run -p coop-a2a --bin coop-gateway   # :7090
```

### Connect adapters (no env lock-in)

Operator+ key. Upserts the registry; MCP also updates the Agent Card.

```bash
# Lindle Agents → fleet
curl -sS -X POST http://127.0.0.1:7090/agents/connect \
  -H 'Authorization: Bearer agent-a-demo-key' -H 'Content-Type: application/json' \
  -d '{"base_url":"http://127.0.0.1:8080","auth_secret":"…","fleet_id":"procurement"}'

# MCP for that agent / fleet (public URL on /.well-known/agent.json)
curl -sS -X POST http://127.0.0.1:7090/agents/connect \
  -H 'Authorization: Bearer agent-a-demo-key' -H 'Content-Type: application/json' \
  -d '{"kind":"mcp","base_url":"http://127.0.0.1:8000/mcp","auth_secret":"…","fleet_id":"procurement","for_agent":"agents-http"}'
```

## Crates

| Crate | Role |
|-------|------|
| `coop-domain` | RBAC · Trust · A2A types · **Fleet** |
| `coop-application` | Adapter + fleet config from env |
| `coop-identity` | AuthN (secret / OAuth2 / OIDC / mTLS) |
| `coop-store` | Redis Iris persistence (auth · agents · fleets) |
| `coop-a2a` | Gateway + adapters + `procurement.sequence` |
| `coop-temporal` | Temporal ContractPipeline worker (draft v1) |
| `coop-tests` | Tests |

Apache-2.0
