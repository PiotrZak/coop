# Coop

A2A **auth hub**: agents authenticate here; Coop routes to registered adapters (AgentsHttp, MAS, MCP, peers, in-hub sequencer).

```text
agent-a / agent-b ──┐
service / Temporal ─┼──► coop-gateway ──► agents-http · mas · …
                    │      AuthN + trust + RBAC
                    │      GET /fleets  (roster only)
```

**Architecture:** [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · **Env vars:** [docs/ENV.md](docs/ENV.md)

Also: [ORCHESTRATOR.md](docs/ORCHESTRATOR.md) · [FLEET.md](docs/FLEET.md) · [TODO_PROCUREMENT.md](docs/TODO_PROCUREMENT.md) · [PLAN_TEMPORAL.md](docs/PLAN_TEMPORAL.md) · [crates/coop-temporal/](crates/coop-temporal/) (Temporal ContractPipeline draft, Rust)

## Procurement journeys

Same skill always: `procurement.sequence` → `target_agent: procurement-orchestrator`.  
Open a stage with `on` (hop tables match [TODO_PROCUREMENT.md](docs/TODO_PROCUREMENT.md) / [`journey.rs`](crates/coop-application/src/journey.rs)).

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
./scripts/up.sh          # coop-gateway :7090 + Temporal :7233 / UI :8088 + worker
./scripts/demo-draft.sh  # ContractPipeline draft → approve gate
./scripts/down.sh
```

Defaults use an agents stub + `COOP_DRY_RUN=1`. For live Lindle hops, set `AGENTS_SERVICE_URL` / `AGENTS_INTERNAL_SECRET` and `COOP_DRY_RUN=0` before `up.sh`.

## Run (local cargo)

```bash
export AGENTS_SERVICE_URL=http://127.0.0.1:8080
export AGENTS_INTERNAL_SECRET=…   # never commit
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
| `coop-a2a` | Gateway + adapters + `procurement.sequence` |
| `coop-temporal` | Temporal ContractPipeline worker (draft v1) |
| `coop-tests` | Tests |

Apache-2.0
