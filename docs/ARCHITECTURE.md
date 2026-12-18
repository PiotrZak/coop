# Coop architecture — team overview

**Audience:** eng + product  
**Status:** hub live; four bounded contexts in migration — [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md)  
**One-liner:** Coop is a **generic A2A auth hub** that brokers calls between agents and backends. It does **not** own procurement domain logic.

**Ownership rule:** Auth + roster + one-skill route live in Coop. Durable *when*/gates live in Temporal (Process). Deal aggregates stay in Lindle. Reasoning graphs stay in Lindle/MAS.

---

## Bounded contexts (share this)

```mermaid
flowchart LR
  subgraph identity [Identity]
    P[Principal · Role · Trust]
  end
  subgraph registry [Registry]
    F[Fleet roster]
    A[Adapters · connect]
  end
  subgraph routing [Routing Hub]
    GW["coop-gateway\nAuthN · membership · dispatch"]
  end
  subgraph process [Process]
    T[Temporal worker · recipes · gates]
  end

  P --> GW
  F --> GW
  A --> GW
  T -->|"HTTP /a2a"| GW
  GW --> L[Lindle]
  GW --> M[MAS]
  GW --> MCP[MCP]
```

| BC | Owns | Does not own | Crates |
|----|------|--------------|--------|
| **Identity** | AuthN, Principal, scopes, trust (gates connect) | Fleet AuthZ, recipes, backend URLs | `coop-identity`, store auth |
| **Registry** | Agents, fleets, connect-first roster | Env backend seed, hop sequencing, deals | `coop-registry`, store agents/fleets |
| **Routing** | One-skill dispatch, membership check | Durable waits, LLM graphs | `coop-a2a` |
| **Process** | Temporal workflows (*when*) | AuthN, contract aggregates | `coop-temporal` (+ `coop-recipes` hop *what*) |

Full map + ubiquitous language: **[BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md)**.

---

## Overview (runtime)

```mermaid
flowchart LR
  subgraph callers [Who calls]
    B[Operator / Service]
    S[Service / Temporal]
  end

  subgraph hub [Routing — coop-gateway]
    CARD["Agent Card"]
    A2A["POST /a2a"]
    FLEET["GET /fleets"]
    AUTH[Identity + membership]
  end

  subgraph backends [Registry targets]
    L[agents-http → Lindle]
    M[mas → MAS]
    MCP[mcp]
  end

  Redis[(Redis hub store)]

  B --> A2A
  S --> A2A
  A2A --> AUTH
  AUTH --> L & M & MCP
  Redis --> AUTH
  CARD -.-> A2A
  FLEET -.-> Redis
```

### What Coop is

| Coop **is** | Coop **is not** |
|-------------|-----------------|
| AuthN/Z + trust for A2A `message/send` | A procurement product / ERP |
| Skill → adapter routing (`target_agent`) | Owner of RFQ / INS / contract models |
| Agent Card advertising hub skills | Full A2A SDK (A2A-**shaped** JSON-RPC + card) |
| Fleet **roster** (systems-only membership) | Durable workflow engine (that’s Temporal / Process) |
| Demo hop runner when explicitly enabled | Default multi-hop orchestrator in prod |

### Where logic lives

| Concern | System |
|---------|--------|
| Insights, contract MSA/DPA, **counterpartyA/B** | **Lindle** (`agents-http`) |
| Pre-pilot questions, answers, Lindle-fit conclusion | **Lindle** |
| Vote / negotiate / research assist | **MAS** (`mas`) |
| Multi-day human gates, fleet runs | **Process** (`coop-temporal`) |
| Richer draft/negotiate reasoning | **LangGraph** inside Lindle/MAS |
| Secure broker | **Routing** hub |

---

## Layers

```text
1. Identity     principals — API keys / OIDC / mTLS · trust gates connect
2. Registry     fleet roster (systems-only) + adapters via connect
3. Routing      AuthN → trust → membership → skill AuthZ → dispatch
4. Adapters     agents-http · mas · mcp · peers · (optional demo sequencer)
5. Process      Temporal worker — recipes, gates, timers
6. Deal data    contracts / counterparties — Lindle only
```

---

## Operating model

### Register (Identity → connect → Redis)

| Step | How |
|------|-----|
| Redis store | `COOP_REDIS_URL` + `COOP_SECRETS_KEK`; prod `COOP_REQUIRE_REDIS=1` — [STORE.md](./STORE.md) |
| Identity | Demo principals seeded when Redis empty; AuthN for callers |
| Lindle | `POST /agents/connect` `kind=agents_http` (Service/Admin or OIDC/mTLS) |
| MAS | `POST /agents/connect` `kind=mas` (same fleet) |
| Demo sequencer | `COOP_PROCUREMENT_ORCHESTRATOR=1` (default **off**) |
| Fleets | Updated on connect (`fleet_id`) → Redis `coop:fleet:*` |

Env `AGENTS_*` / `MAS_*` / `COOP_FLEETS_JSON` are **ignored** (warn). See [ENV.md](./ENV.md).

### Reconcile (current → desired)

1. Redis required in prod; Identity-only seed when empty; backends via connect.  
2. Temporal = only durable multi-hop; sequencer = demo.  
3. Systems-only fleets; membership AuthZ on dispatch + gates.  
4. Process control HTTP/CLI stays **out of** `coop-gateway`.  
5. Hop *what* in `coop-recipes`; Process owns *when*; Registry keeps skill→route catalogs.  
6. Temporal payloads use Lindle refs (`contractId` / `tenantId`) — no counterparty fields.

Workstreams: [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md).

---

## Crates

| Crate | BC | Role |
|-------|-----|------|
| `coop-domain` | shared kernel | RBAC · Trust · Fleet · A2A types |
| `coop-identity` | Identity | AuthN |
| `coop-registry` | Registry | skill→route catalogs · skill→scope · `RegistryConfig` |
| `coop-recipes` | shared kernel | Hop tables (journey *what*) |
| `coop-store` | Identity + Registry persistence | Redis auth · agents · fleets (infra, not a BC) |
| `coop-a2a` | Routing | Gateway + adapters (+ demo sequencer) |
| `coop-temporal` | Process | Worker · start/signal · uses recipes |
| `coop-tests` | — | Tests |
