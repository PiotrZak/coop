# Coop

A2A **auth hub**: agents authenticate here; Coop routes to registered adapters (AgentsHttp, MAS, MCP, peers, in-hub sequencer).

```text
agent-a / agent-b ──┐
service / Temporal ─┼──► coop-gateway ──► agents-http · mas · …
                    │      AuthN + trust + RBAC
                    │      GET /fleets  (roster only)
```

**Architecture:** [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · **Env vars:** [docs/ENV.md](docs/ENV.md) · **Redis Iris:** [docs/STORE.md](docs/STORE.md) · **Coop5. Agents (plan):** [docs/COOP5_AGENTS.md](docs/COOP5_AGENTS.md)


Also: [ORCHESTRATOR.md](docs/ORCHESTRATOR.md) · [FLEET.md](docs/FLEET.md) · [TODO_PROCUREMENT.md](docs/TODO_PROCUREMENT.md) · [PROCUREMENT_PROCESS.md](docs/PROCUREMENT_PROCESS.md) · [PLAN_PREPILOT.md](docs/PLAN_PREPILOT.md) · [PLAN_TEMPORAL.md](docs/PLAN_TEMPORAL.md) · [PLAN_EXA.md](docs/PLAN_EXA.md)

## Exa.ai (planned)

Web search/fetch as a **system** backend via existing MCP adapter → `https://mcp.exa.ai/mcp`. Coop brokers; Lindle stays deal truth. Needs `x-api-key` auth style + dedicated `exa` env/fleet id — see [docs/PLAN_EXA.md](docs/PLAN_EXA.md).

## Procurement journeys

Same skill always: `procurement.sequence` → `target_agent: procurement-orchestrator`.  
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

## Run

```bash
export AGENTS_SERVICE_URL=http://127.0.0.1:8080
export AGENTS_INTERNAL_SECRET=…   # never commit
# Redis (durable auth + agents + fleets) — see docs/STORE.md
# docker compose up -d redis
# export COOP_REDIS_URL=redis://127.0.0.1:6379/0
# export COOP_SECRETS_KEK=…          # required to seed encrypted outbound secrets
# # or Redis Cloud: COOP_REDIS_URL='rediss://default:PASSWORD@…' + COOP_REQUIRE_REDIS=1
# optional: MAS_BASE_URL=http://127.0.0.1:8000
# optional: COOP_FLEETS_JSON='[…]'   # else demo fleet "procurement" when sequencer on
# optional: COOP_PROCUREMENT_ORCHESTRATOR=0  # disable in-hub sequencer

cargo run -p coop-a2a --bin coop-gateway
cargo run -p coop-a2a --bin coop-demo
```

## Crates

| Crate | Role |
|-------|------|
| `coop-domain` | RBAC · Trust · A2A types · **Fleet** |
| `coop-application` | Adapter + fleet config from env |
| `coop-identity` | AuthN (secret / OAuth2 / OIDC / mTLS) |
| `coop-store` | Redis Iris persistence (auth · agents · fleets) |
| `coop-a2a` | Gateway + adapters + `procurement.sequence` |
| `coop-tests` | Tests |

Apache-2.0
