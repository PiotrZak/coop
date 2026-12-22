# Architecture

Coop is a generic **A2A auth hub**: callers authenticate here, Coop checks identity, assurance, RBAC, and fleet membership, and routes one skill to a registered adapter (`agents-http` → Lindle, `mas`, `mcp`, peers, or the demo-only sequencer). Deal truth stays in Lindle; durable waits stay in Temporal; reasoning graphs stay in Lindle/MAS.

**Docs index:** [ARCHITECTURE](./ARCHITECTURE.md) · [SECURITY_AND_DATA](./SECURITY_AND_DATA.md) · [WORKFLOWS](./WORKFLOWS.md) · [OPERATIONS](./OPERATIONS.md) · [ROADMAP](./ROADMAP.md)

---

## Bounded Contexts

```mermaid
flowchart LR
  subgraph coop [Coop]
    ID[Identity]
    REG[Registry]
    ROUTE[Routing Hub\ncoop-gateway]
    PROC[Process\ncoop-temporal]
  end
  Caller --> ID
  ID --> ROUTE
  REG --> ROUTE
  PROC -->|HTTP /a2a · GET /fleets| ROUTE
  ROUTE --> Backends[Lindle · MAS · MCP · peers]
  ID --> Redis[(Redis store)]
  REG --> Redis
```

| BC | Owns | Does not own | Crates |
|----|------|--------------|--------|
| **Identity** | AuthN (API key / OIDC / mTLS), `Principal`, `Role`, `Scope`, `AssuranceLevel`, `IdentityProof` | Fleet membership AuthZ, skill catalogs, backend URLs, deal data | `coop-identity`, `coop-store` auth |
| **Registry** | Agents, fleets, connect-first roster, skill→route catalogs, skill→`Scope`, Redis agent/fleet keys | Env backend seed, hop sequencing (*when*), contract models | `coop-registry`, `coop-store` agents/fleets |
| **Routing** | `coop-gateway`: HTTP surface, membership check, one-skill dispatch, thin adapters | Multi-day waits, LLM graphs, deal aggregates | `coop-a2a` |
| **Process** | Temporal workflows, gates, timers (*when*), start/signal CLIs | AuthN, fleet mutation, counterparty/deal payloads | `coop-temporal` (+ shared `coop-recipes`) |

**Shared kernels:** `coop-domain` (RBAC, trust/assurance, fleet, A2A types) · `coop-recipes` (shared hop *what* tables used by Process and the demo sequencer).  
**Outside Coop:** Lindle (deal truth, insights, contracts, counterparties, pre-pilot Q&A) · MAS (vote, negotiate, research assist) · LangGraph (hop reasoning inside Lindle/MAS) · Temporal Cloud (hosted Process persistence).

**Known boundary tension:** Target rule keeps Temporal out of `coop-gateway`, and `PROCESS` intends CLI/worker-only control. Currently `coop-a2a` depends on `temporalio-client` and exposes `/fleets/{id}/runs*` (`temporal_fleet.rs`) for the PrePilot/Onboarding MVP. Decide whether to keep that edge client or move it to a separate process service.

### Crate map

| Crate | BC | Role |
|-------|----|------|
| `coop-domain` | shared kernel | RBAC, assurance, fleet, A2A types |
| `coop-registry` | Registry | Skill→route catalogs, skill→scope, `RegistryConfig` |
| `coop-recipes` | shared kernel | Shared hop tables, briefing, MCP payload helpers |
| `coop-identity` | Identity | AuthN (secret / OAuth2 / OIDC / mTLS) |
| `coop-store` | infra | Redis store (auth, agents, fleets, results, runs, audit) |
| `coop-a2a` | Routing | Gateway, adapters, demo sequencer |
| `coop-temporal` | Process | Temporal worker, `start`/`signal` CLIs |
| `coop-tests` | — | Integration & invariant tests |

---

## Request Flow & Operating Model

```text
Caller --Bearer--> AuthN (coop-identity)
                     → Principal + IdentityProof → AssuranceLevel (proof only)
                     → Scope permission ∧ min assurance
                     → Fleet co-membership (or scoped Service/Admin grant)
                     → Dispatch to adapter (agents-http | mas | mcp | peer | demo sequencer)
```

- **Connect-first:** Gateway boots with empty backends. Register Lindle, MAS, MCP, or peers via `POST /agents/connect` (`agent:register` + High assurance). Env `AGENTS_*`, `MAS_*`, `COOP_MCP_URL`, `COOP_PEERS_JSON`, `COOP_FLEETS_JSON` are ignored.
- **Demo sequencer:** `procurement-orchestrator` (`procurement.sequence`) is **not** Process BC. Enable only with `COOP_PROCUREMENT_ORCHESTRATOR=1` (off by default in prod).
- **Reconcile:** Redis required in prod (`COOP_REQUIRE_REDIS=1`); Temporal = only durable multi-hop engine; systems-only fleets; Temporal payloads carry Lindle refs (`contractId`, `tenantId`), never counterparties.

### Skill → scope

| Pattern | Scope |
|---------|-------|
| `*.read` | `task:read` |
| `*.consult` | `agent:consult` |
| `peer.message` | `tool:invoke` |
| `agent.register` | `agent:register` |
| other | `task:execute` |

---

## Default Adapter Skill Catalogs

### `agents-http` (Lindle)

| Skill | Method | Upstream |
|-------|--------|----------|
| `investigate.execute` / `investigate.read` | POST / GET | `/agents/investigate` · `/agents/investigate/{tenantId}/{insightId}/{correlationId}` |
| `correlate.execute` | POST | `/agents/correlate` |
| `lindle.negotiate` | POST | `/agents/negotiate` |
| `portfolio.optimize` | POST | `/agents/optimize-portfolio` |
| `feedback.execute` | POST | `/agents/feedback` |
| `tenant_profile.read` | GET | `/agents/tenant-profile/{tenantId}` |
| `contract.request` / `draft` / `dpa` / `read` | POST / GET | `/agents/contract/*` |
| `prepilot.ask` / `prepilot.synthesize` | POST | `/agents/prepilot/ask` · `/agents/prepilot/synthesize` |
| `onboarding.provision` / `onboarding.status` | POST / GET | `/agents/onboard` · `/agents/onboard/{tenantId}` |
| `runs.read` | GET | `/agents/runs` |
| `task.execute` / `task.read` | POST | legacy opaque `/agents/task.*` |

### `mas` (MultiAgentSystem)

Defaults are procurement-sized: `vote`, `group_chat.execute`, `negotiate.execute`, `negotiate.read`, `finance.read`, `data.read`, `agents.read`, `raport.consult`.

### `procurement-orchestrator` (demo only)

One skill: `procurement.sequence`. Accepts `on` (journey event), optional `sequence[]` injection, `dry_run`, `allow_stubs`, `allow_writes`, `forward_prior` (default `true`), `data`, and `steps.{id|skill}`. See [WORKFLOWS.md](./WORKFLOWS.md).

---

## Coop5. Agents Layer Mapping (planned)

Maps Coop onto [Yarchi's 5 levels of AI agents](https://x.com/undefinedKi/status/2104569496564367837) without moving brains into the hub:

| Layer | Coop owns | Leave upstream |
|-------|-----------|----------------|
| **1. Context** | Opaque `message.parts`; document control keys (`goal`, `done`, `on`, `fleet_id`, `dry_run`, `max_hops`, `sequence`, `steps`, `data`) | Prompt packing, RAG, cache order |
| **2. Loop** | Checklist stops (`human_gate`, error, planned `max_hops` cap) | LangGraph think/act · Temporal durability |
| **3. Jev** | Deterministic policy gate (AuthN → Assurance → RBAC → Fleet) before I/O | Optional classifier before `Temporal.start` |
| **4. Harness** | **Primary Coop product** — identity, scopes, adapters, card, fleet ACL, gates | Sandboxes, domain secrets |
| **5. Evals** | Behavioral hub tests (`layers_eval.rs`: denied RBAC/fleet, gate stop, `max_hops`) | Golden model answers, Langfuse |

Implementation order when scheduled: fleet AuthZ (shipped) → `max_hops` → card control-key contract → behavioral eval suite → Langfuse.
