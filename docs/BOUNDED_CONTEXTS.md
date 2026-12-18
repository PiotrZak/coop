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

**Crate rule:** `domain ← identity | registry ← store ← a2a`; `recipes` shared by Process + demo sequencer.  
`coop-temporal` talks to the hub **only over HTTP** — never as a library dependency of `coop-a2a`.

---

## 1. Identity

**Question:** Who is calling, how strongly they proved it, and what permissions they hold?

| | |
|--|--|
| **Owns** | `Principal`, `Role`, `Scope`, `AssuranceLevel`, `IdentityProof`, AuthN (API key / OIDC / mTLS), shared AuthZ contract |
| **Does not own** | Fleet membership AuthZ, skill→scope mapping, skill catalogs, Temporal lifecycle, deal data, backend URLs |
| **Ubiquitous language** | principal, agent_id, tenant_id, role, scope, assurance, proof, fleet_ids (scoped grant) |
| **Crate homes** | `coop-domain` (types) · `coop-identity` (AuthN) · `coop-store` auth layer (`coop:auth:*`) |

### Assurance vs authority

| Input | Effect |
|-------|--------|
| **Assurance** | From proof only: SharedSecret→Low · OIDC/OAuth2→Medium · mTLS→High. Roles never raise assurance. |
| **Authority** | Roles → permissions (`Scope`). Proof never raises permissions. |
| **Skill gate** | `authorize_with_assurance` = has permission ∧ assurance ≥ min (min step-up is P2) |
| **Connect** | skill `agent.register` → `agent:register` permission (Service/Admin). Not Operator. |
| **Fleet scope** | Service/Admin may list `fleet_ids` for explicit grants — **no** blanket all-fleets bypass |
| **Revocation** | Disabled principal / revoked credential → AuthN reject; suspended fleet/member → AuthZ deny |
| **Hardening** | Forged mTLS proxy headers rejected when mTLS AuthN off; conflicting credential identities reject |
| **Missing fleet HTTP** | **403** (no enumeration) |

Fleet membership is **not** assurance and **not** a role grant (Routing AuthZ). Security contract: [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md) (Identity · Assurance · Authorization) + [PLAN_FLEETS.md](./PLAN_FLEETS.md).

Lindle/MAS are **not** Identity principals — they are Registry systems registered after Identity allows connect.

---

## 2. Registry

**Question:** Who is connected and invocable on which fleet?

| | |
|--|--|
| **Owns** | Agent registry, fleet roster, Identity-gated `POST /agents/connect`, Redis agent/fleet keys, skill→route catalogs, skill→`Scope` mapping |
| **Does not own** | Hop sequencing (*when*), contract/counterparty models, env backend seed |
| **Ubiquitous language** | fleet, roster member, system backend, connect, adapter |
| **Crate homes** | `coop-domain::Fleet` · `coop-registry` · `coop-store` agents+fleets · gateway `http/registry` |

**Hard decisions**

- **Connect-first** — Lindle (`agents_http`) then MAS (`mas`); no `AGENTS_*` / `MAS_*` boot seed  
- **Systems-only roster** — gate/dispatch allow = membership  
- **Single** `coop_domain::Fleet` model (Temporal’s JSON view is a projection)  

**Redis** is the hub **store** (auth + agents + fleets). Do not call the product “Iris”; Redis is infrastructure. See [STORE.md](./STORE.md) · [REDIS_IRIS.md](./REDIS_IRIS.md).
---

## 3. Routing (Hub)

**Question:** May this principal invoke this skill on this target, and which adapter runs it?

| | |
|--|--|
| **Owns** | Gateway HTTP surface for AuthN + Registry + one-skill `message/send`, RBAC skill→scope, fleet membership check before dispatch, thin adapters |
| **Does not own** | Multi-day waits, hop recipes (Process), deal aggregates, LLM graphs |
| **Ubiquitous language** | hub, dispatch, target_agent, skill, adapter, membership |
| **Crate homes** | `coop-a2a` (`HubService`, `adapters/`, gateway `http/{identity,registry,routing}`) |

**Gateway = Identity + Registry HTTP + Routing only.**  
In-hub `LocalOrchestrator` / `procurement.sequence` is **demo/dev** (`COOP_PROCUREMENT_ORCHESTRATOR=1`); default **off** in prod — not Process BC.

---

## 4. Process (Temporal)

**Question:** When do hops run, pause, and resume?

| | |
|--|--|
| **Owns** | Durable workflows, gates, timers (*when*), process-control CLI/HTTP **outside** `coop-gateway` |
| **Does not own** | AuthN, fleet mutation, hop *what* tables alone (shared `coop-recipes`), Lindle contract/counterparty fields in payloads |
| **Ubiquitous language** | workflow, gate, signal, hop, recipe, run_key, fleet_id, Lindle ref (`contractId` / `tenantId`) |
| **Crate homes** | `coop-temporal` (worker, re-exports `coop-recipes`, start/signal bins) · `coop-recipes` (shared hop vocabulary) |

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

See [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md):

1. Docs + language (this file)  
2. Prod Redis SSOT (`COOP_REQUIRE_REDIS`)  
3. Fleet membership AuthZ on dispatch + gates  
4. Systems-only fleets  
5. Process control out of gateway  
6. Sequencer default off  
7. Recipes in Process BC  
8. Purge deal leakage from Temporal packages  
9. **Identity-gated connect-first** — no env agent/fleet seed; `kind=mas` on connect  
