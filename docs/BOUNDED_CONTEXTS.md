# Coop bounded contexts

**Status:** target architecture (migration in progress)  
**Spine:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) · [FLEET.md](./FLEET.md) · [STORE.md](./STORE.md)

Coop stays a **generic A2A auth hub**, not a procurement product.

**Ownership rule:** Auth + roster + one-skill route live in Coop. Durable *when*/gates live in Temporal (Process). Deal aggregates stay in Lindle. Reasoning graphs stay in Lindle/MAS.

---

## Context map (four Coop-owned BCs)

```mermaid
flowchart TB
  subgraph coop [Coop]
    ID[Identity]
    REG[Registry]
    ROUTE[Routing Hub]
    PROC[Process Temporal]
  end

  Caller[Caller principal] -->|AuthN| ID
  ID -->|Principal TrustProof| ROUTE
  REG -->|roster adapters| ROUTE
  ROUTE -->|one skill dispatch| Backends[Lindle MAS MCP peers]
  PROC -->|HTTP /a2a Service key| ROUTE
  PROC -->|load fleet| REG
  REG --> Redis[(Redis hub store)]
  ID --> Redis
```

| Relationship | From → To | Style |
|--------------|-----------|--------|
| Authenticate | Caller → Identity | Customer/supplier (caller presents proof) |
| Authorize invoke | Routing → Identity | Conformist (uses Principal/Role/Scope) |
| Resolve target | Routing → Registry | Conformist (adapter + fleet membership) |
| Start / signal runs | Process → Routing | Open-host (Process calls hub over HTTP only) |
| Load roster | Process → Registry | Via Routing HTTP `GET /fleets/{id}` — no shared Temporal types in gateway |
| Persist auth/agents/fleets | Identity + Registry → Redis | Shared kernel *storage* (`coop-store`); not a product named “Iris” |

**Crate rule:** `domain ← identity | application ← store ← a2a`.  
`coop-temporal` talks to the hub **only over HTTP** — never as a library dependency of `coop-a2a`.

---

## 1. Identity

**Question:** Who is calling, and how much do we trust them?

| | |
|--|--|
| **Owns** | `Principal`, `Role`, `Scope`, `TrustScore`, `IdentityProof`, AuthN (API key / OIDC / mTLS) |
| **Does not own** | Fleet membership AuthZ, skill catalogs, Temporal lifecycle, deal data |
| **Ubiquitous language** | principal, agent_id, tenant_id, role, scope, trust band, proof |
| **Crate homes** | `coop-domain` (types) · `coop-identity` (AuthN) · `coop-store` auth layer (`coop:auth:*`) |

---

## 2. Registry

**Question:** Who is connected and invocable on which fleet?

| | |
|--|--|
| **Owns** | Agent registry, fleet roster, `POST /agents/connect`, adapter config seed, Redis agent/fleet keys |
| **Does not own** | Skill AuthZ verbs, hop sequencing, contract/counterparty models |
| **Ubiquitous language** | fleet, roster member, system backend, connect, adapter, `RegistrySeed` (env/bootstrap seed; formerly “orchestrator config”) |
| **Crate homes** | `coop-domain::Fleet` · `coop-application` (seed / skill→route catalogs) · `coop-store` agents+fleets · gateway connect HTTP |

**Hard decisions**

- **Systems-only roster** — no separate speaker role; gate/dispatch allow = membership  
- **Single** `coop_domain::Fleet` model (Temporal’s JSON view is a projection)  
- `OrchestratorConfig` → **`RegistrySeed`** (type alias; rename in docs first)

**Redis** is the hub **store** (auth + agents + fleets). Do not call the product “Iris”; Redis is infrastructure. See [STORE.md](./STORE.md) · [REDIS_IRIS.md](./REDIS_IRIS.md) (optional Redis module ideas — not Coop’s product name).

---

## 3. Routing (Hub)

**Question:** May this principal invoke this skill on this target, and which adapter runs it?

| | |
|--|--|
| **Owns** | Gateway HTTP surface for AuthN + Registry + one-skill `message/send`, RBAC skill→scope, fleet membership check before dispatch, thin adapters |
| **Does not own** | Multi-day waits, hop recipes (Process), deal aggregates, LLM graphs |
| **Ubiquitous language** | hub, dispatch, target_agent, skill, adapter, membership |
| **Crate homes** | `coop-a2a` (`HubService`, gateway, connectors) |

**Gateway = Identity + Registry HTTP + Routing only.**  
In-hub `LocalOrchestrator` / `procurement.sequence` is **demo/dev** (`COOP_PROCUREMENT_ORCHESTRATOR=1`); default **off** in prod.

---

## 4. Process (Temporal)

**Question:** When do hops run, pause, and resume?

| | |
|--|--|
| **Owns** | Durable workflows, gates, timers, journey hop **recipes**, process-control CLI/HTTP **outside** `coop-gateway` |
| **Does not own** | AuthN, fleet mutation, Lindle contract/counterparty fields in payloads (use Lindle refs only) |
| **Ubiquitous language** | workflow, gate, signal, hop, recipe, run_key, fleet_id, Lindle ref (`contractId` / `tenantId`) |
| **Crate homes** | `coop-temporal` (worker, `journey` recipes, start/signal bins, optional process API) |

Process starts/signals via **Service** principal → hub `/a2a`. It loads fleets via hub HTTP. No Temporal SDK inside `coop-gateway`.

---

## Outside Coop (anti-corruption)

| System | Owns | Coop relationship |
|--------|------|-------------------|
| **Lindle** | Deal truth, RFQ/INS/contract, counterparties, pre-pilot Q&A content | Downstream of Routing (`agents-http`) |
| **MAS** | Vote / negotiate / research assist | Downstream of Routing (`mas`) |
| **LangGraph** | Hop *reasoning* | Inside Lindle/MAS — never inside gateway |
| **Temporal Cloud** | Hosted persistence for Process | Ops for Process BC — [DEPLOY.md](./DEPLOY.md) |

---

## Migration checklist (code)

See plan todos and [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md):

1. Docs + language (this file)  
2. Prod Redis SSOT (`COOP_REQUIRE_REDIS`)  
3. Fleet membership AuthZ on dispatch + gates  
4. Systems-only fleets  
5. Process control out of gateway  
6. Sequencer default off  
7. Recipes in Process BC  
8. Purge deal leakage from Temporal packages  
