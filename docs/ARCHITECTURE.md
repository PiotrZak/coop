# Coop architecture — team overview

**Audience:** eng + product  
**Status:** hub live; Fleet + demo sequencer live; Temporal / LangGraph planned  
**One-liner:** Coop is a **generic A2A auth hub** that brokers calls between agents and backends. It does **not** own procurement domain logic.

---

## Overview (share this)

```mermaid
flowchart LR
  subgraph speakers [Who speaks]
    B[agent-a]
    V[agent-b]
    T[Temporal / service]
  end

  subgraph coop [Coop hub]
    CARD["Agent Card\n/.well-known/agent.json"]
    A2A["POST /a2a\nmessage/send"]
    FLEET["GET /fleets\nroster only"]
    AUTH[AuthN · Trust · RBAC]
  end

  subgraph systems [Who is invoked]
    SEQ[procurement-orchestrator]
    L[agents-http → Lindle]
    M[mas → MAS]
  end

  B --> A2A
  V --> A2A
  T --> A2A
  T -.->|start fleet run| FLEET
  A2A --> AUTH
  AUTH --> SEQ
  AUTH --> L
  AUTH --> M
  SEQ --> L
  SEQ --> M
  CARD -.-> A2A
```

### What Coop is

| Coop **is** | Coop **is not** |
|-------------|-----------------|
| AuthN/Z + trust for A2A `message/send` | A procurement product / ERP |
| Skill → adapter routing (`target_agent`) | Owner of RFQ / INS / contract models |
| Agent Card advertising hub skills | Full A2A SDK (we use an A2A-**shaped** JSON-RPC + card) |
| Fleet **roster** (who may talk vs who is called) | Durable workflow engine (that’s Temporal) |
| Demo hop runner (`procurement.sequence`) | LLM graph runtime (that’s LangGraph in Lindle/MAS) |

### Where logic lives

| Concern | System |
|---------|--------|
| Insights, contract MSA/DPA, **counterpartyA/B** | **Lindle** (`agents-http`) |
| Pre-pilot questions, answers, Lindle-fit conclusion | **Lindle** ([PLAN_PREPILOT](../../Lindle/docs/plan(todo)/PLAN_PREPILOT.md)) |
| Vote / negotiate / research assist | **MAS** (`mas`) |
| Multi-day human gates, start fleet runs (incl. PrePilotAnalysis) | **Temporal** in Coop ([PLAN_TEMPORAL](./PLAN_TEMPORAL.md) · [PLAN_PREPILOT](./PLAN_PREPILOT.md)) |
| Richer draft/negotiate reasoning | **LangGraph** inside Lindle/MAS (planned) |
| Secure broker between all of the above | **Coop** |

---

## Layers (detail)

```text
1. Identity     principals — API keys / OIDC / mTLS
2. Fleet        roster — role: agent (speaks) | system (invoked)
3. Hub          AuthN → trust → AuthZ → route
4. Adapters     agents-http · mas · mcp · peers · procurement-orchestrator
5. Upstream     Lindle · MAS · Temporal worker
6. Deal data    contracts / counterparties — Lindle only
```

| Layer | Helps | Does not |
|-------|-------|----------|
| Fleet | Temporal knows who to call / who approves | Auth or dispatch |
| Hub | Secure generic A2A | Domain types |
| `procurement.sequence` | Demo multi-hop | Durable waits |
| Temporal | Starts **fleet** + gates/timers | Inside `coop-gateway` |
| LangGraph | Smarter hop output | Phase orchestration |

---

## Operating model

### 1) Register (Redis Iris + environment)

| Register | Config / result |
|----------|-----------------|
| Iris | Redis (`COOP_REDIS_URL` + `COOP_SECRETS_KEK`; Docker or Cloud) — auth under `coop:auth:*`, agents, fleets (`coop-store` layers) |
| Lindle | `AGENTS_SERVICE_URL` → adapter `agents-http` (seeded into Iris when empty) |
| MAS | `MAS_BASE_URL` → adapter `mas` |
| Sequencer (demo) | on by default → `procurement-orchestrator` |
| Speakers | Demo keys (hashed in Iris) / in-memory demo if Redis unset |
| Fleet | Iris `coop:fleet:*`, else `COOP_FLEETS_JSON` / demo **`procurement`** — see [ENV.md](./ENV.md) |

### 2) Run

**Demo today**

`POST /a2a` → `procurement.sequence` + `on` (domain event) → stage hops to `agents-http` / `mas` → stop on human gate → response `next` → caller continues with that event (or inject `sequence[]`).

**Production (planned)**

`Temporal.start({ fleetId: "procurement", workflow, contractId, … })` → `GET /fleets/…` → activities via Coop `/a2a` to **system** agents → gate signals from **agent** principals → id `proc:{fleetId}:{contractId}`.

---

## Journeys — one fleet

Fleet **`procurement`**: speakers `agent-a` / `agent-b`; systems `procurement-orchestrator`, `agents-http`, `mas`.

Recipes in [`journey.rs`](../crates/coop-application/src/journey.rs) (DDD stages, EDA handoffs). Coop does **not** own RFQ/contract aggregates. Pre-pilot **content** lives in Lindle; Temporal **orchestration** for all of these runs lives in Coop.

| Journey | Where | Job |
|---------|-------|-----|
| **Pre-pilot Analysis** | Temporal in Coop · skills in Lindle | Ask → collect → Lindle-fit conclusion ([PLAN_PREPILOT](./PLAN_PREPILOT.md)) |
| **Capability journey** | `on: capability.journey` | Discover → analyze → decide → negotiate → act → audit |
| **Contract pipeline** | `on: contract.pipeline.*` | MSA/DPA → gates → negotiate → votes → legal/signature |

```text
Register → PrePilotAnalysis (optional intake)
        → capability.journey (signals)
        → insight needs contract
        → contract.pipeline.draft → human review
        → contract.pipeline.negotiate → …
        → contract.pipeline.close → signature
        → readout
```

Deal **counterparties** only on Lindle contract payloads — never as Fleet “sides”.

---

## A2A surface (what peers see)

| Endpoint | Role |
|----------|------|
| `GET /.well-known/agent.json` | Hub **Agent Card** (skills, security, MCP via `capabilities.extensions`) |
| `POST /a2a` | JSON-RPC `message/send` (`skill`, optional `target_agent`, message parts) |
| `POST /agents/connect` | Runtime register `agents_http` / `a2a_peer` / `mcp` (optional `fleet_id`, `for_agent`) |
| `GET /fleets` · `/fleets/{id}` | Roster (not part of auth) |
| `GET /whoami` | Auth introspection |

Protocol is **A2A-inspired** (card + JSON-RPC skills), not an external A2A SDK dependency. Skills stay opaque strings; adapters map them to HTTP.

---

## Related docs

| Doc | For |
|-----|-----|
| [ENV.md](./ENV.md) | **Necessary vs optional env vars** |
| [COOP5_AGENTS.md](./COOP5_AGENTS.md) | **Coop5. Agents** — five layers × hub (plan only) |
| [ORCHESTRATOR.md](./ORCHESTRATOR.md) | Skill tables, curl |
| [FLEET.md](./FLEET.md) | Roster model |
| [STRATEGY_PROCUREMENT.md](./STRATEGY_PROCUREMENT.md) | **Business operate** — two loops, gates, money path |
| [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) | **6 workstreams** (2/person) + hub/fleet checklist |
| [TODO_TEMPORAL.md](./TODO_TEMPORAL.md) | #2 Temporal *when* + pre-pilot |
| [TODO_LANGGRAPH.md](./TODO_LANGGRAPH.md) | #3 LangGraph hop *how* |
| [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) | #4 Pilot + skills / hop recipes |
| [TODO_DEVOPS.md](./TODO_DEVOPS.md) | #5 Cloud Run / Temporal Cloud / Redis |
| [TODO_PLATFORM.md](./TODO_PLATFORM.md) | #6 Store · Exa/SO MCP · Langfuse |
| [REDIS_IRIS.md](./REDIS_IRIS.md) | Redis Iris capabilities vs Coop benefit (evaluate) |
| [PROCUREMENT_PROCESS.md](./PROCUREMENT_PROCESS.md) | Full P2P / sourcing cycle + pain-point map |
| [PLAN_PREPILOT.md](./PLAN_PREPILOT.md) | PrePilotAnalysis Temporal in Coop (domain → Lindle) |
| [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) | Temporal design (deep) |
| [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) | LangGraph design (deep) |
| [DEPLOY.md](./DEPLOY.md) | GCP Cloud Run + CI/CD runbook |
| [PLAN_EXA.md](./PLAN_EXA.md) | Exa design (deep) |
| [A2A_AUTH_AND_FLOW.md](./A2A_AUTH_AND_FLOW.md) | Auth hop detail |
