# Coop as A2A auth hub

**Purpose:** foreign agents authenticate to Coop; Coop routes to **any registered agent adapter**.  
Full picture: [ARCHITECTURE.md](./ARCHITECTURE.md) (register → fleet → sequence / Temporal).

```text
Foreign A2A agent  --A2A-->  coop-gateway  --+--> AgentsHttp / MAS / MCP / peers / sequencer
```

## Env

**Full list:** [ENV.md](./ENV.md).

Quick procurement demo: start gateway → Identity-gated `POST /agents/connect` for Lindle then MAS (`gateway-service-key`). See [ENV.md](./ENV.md). Optional sequencer: `COOP_PROCUREMENT_ORCHESTRATOR=1`.

Skill→route maps are fixed in code (Lindle + MAS catalogs applied on connect).

### Procurement orchestrator (in-hub peer)

Registered as `target_agent=procurement-orchestrator`. **One skill:** `procurement.sequence` — runs the journeys already defined in [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md).

| Field | Role |
|-------|------|
| `on` | `capability.journey` · `risk.renewal.market_scan` · `contract.pipeline.draft` · `contract.pipeline.negotiate` · `contract.pipeline.close` |
| `sequence[]` | Inject hops after a stage, or full custom if `on` omitted |
| `dry_run` | Plan only |
| `data` / `steps.{id\|skill}` | Shared or per-hop payload |

```text
risk.renewal.market_scan        → Risk & renewal market scan (Lindle signals → Pipeworx tenders)
capability.journey              → MCP pull (mcp-lindle) → push (pipeworx)
                                → Discover → Analyze → Decide → Negotiate → Act → Audit
contract.pipeline.draft         → request → draft → dpa → «review_drafts»
        └─ next ──────────────► contract.pipeline.negotiate → … → «approve_terms»
        └─ next ──────────────► contract.pipeline.close → votes → «legal» → «signature»
```

Hop tables match the TODO doc. Prior hop results are forwarded as `prior_hops` on later hops (`forward_prior: false` to disable). Human gate → response `next`; continue with that `on`.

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

### AgentsHttp (Lindle) — default skills

| Skill | Method | Upstream |
|-------|--------|----------|
| `investigate.execute` | POST | `/agents/investigate` |
| `investigate.read` | GET | `/agents/investigate/{tenantId}/{insightId}/{correlationId}` |
| `correlate.execute` | POST | `/agents/correlate` |
| `lindle.negotiate` | POST | `/agents/negotiate` |
| `portfolio.optimize` | POST | `/agents/optimize-portfolio` |
| `feedback.execute` | POST | `/agents/feedback` |
| `tenant_profile.read` | GET | `/agents/tenant-profile/{tenantId}` |
| `contract.request` | POST | `/agents/contract/request` |
| `contract.draft` | POST | `/agents/contract/draft` (MSA from data) |
| `contract.dpa` | POST | `/agents/contract/dpa` (DPA from data volumes/categories) |
| `contract.read` | GET | `/agents/contract/{tenantId}/{contractId}` |
| `runs.read` | GET | `/agents/runs` |
| `task.execute` / `task.read` | POST | legacy opaque `/agents/task.*` |

Path `{params}` come from message data (`tenantId` falls back to adapter default).

### MasHttp

`MasHttp` is a generic skill→route map. Defaults are procurement-sized (`vote`, `negotiate.*`, `finance.read`, …).

### Vote

```bash
curl -s -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer gateway-service-key' \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"1","method":"message/send","params":{
    "skill":"vote","target_agent":"mas",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "decision":"Is migrating to terraform a good idea?",
      "pair_ids":["news1","reco1","ene1"]
    }}]}
  }}'
```

Listen: `127.0.0.1:7090`.

## Skill → scope

| Pattern | Scope |
|---------|-------|
| `*.read` | `task:read` |
| `*.consult` | `agent:consult` |
| `peer.message` | `tool:invoke` |
| other | `task:execute` |

Pass `params.target_agent` to pin an adapter.

## Trust

[`TrustScore`](../crates/coop-domain/src/trust.rs) from role + proof; responses may include `coop_trust`.

Langfuse: [TODO_LANGFUSE.md](./TODO_LANGFUSE.md).  
Procurement flows: [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md).  
Fleet / Temporal: [FLEET.md](./FLEET.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md).
