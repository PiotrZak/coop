# PLAN — Fleets

**Status:** adopted target design (ChatGPT design review folded in)  
**As-built:** [RESEARCH_FLEETS.md](./RESEARCH_FLEETS.md) · Product short: [FLEET.md](./FLEET.md)  
**Identity / assurance / AuthZ (companion):** [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md)

**Principle:** Fleet is a **trust boundary and membership ACL**, not a business entity and not an infrastructure silo.

```text
Fleet membership is evaluated at the authorization boundary, against authoritative
or sufficiently fresh Registry state. No component may infer membership from
connection state, workflow metadata, tenant labels, cached roster data of unknown
revision, or the mere existence of an agent.
```

---

## 1. Purpose

| Fleet is | Fleet is not |
|----------|--------------|
| Roster + membership ACL for one company / pilot | Deal / counterparty model (Lindle) |
| Namespace for Temporal runs (`fleet_id`) | One fleet per Lindle / MAS / MCP backend |
| Owned by **Registry**; enforced by **Hub**; used by **Process** | Env JSON seed (`COOP_FLEETS_JSON` stays dead) |

### Target architecture

```mermaid
flowchart TB
  subgraph registry [Registry — authoritative]
    F[Fleet identity]
    M[Membership edges]
    R[Revision + audit]
  end

  subgraph proj [Projections — never authority]
    Redis[(Redis projection)]
    Mem[Hub local cache]
  end

  subgraph hub [Hub / Routing]
    AuthN[Authenticate]
    Map[Principal → agent_id]
    AuthZ[Membership AuthZ]
    Route[Dispatch /a2a]
  end

  subgraph process [Process]
    Runs["/fleets/id/runs*"]
    TW[Temporal worker]
  end

  T[(Temporal)]

  F --> Redis
  M --> Redis
  R --> Redis
  Redis --> Mem
  AuthN --> Map --> AuthZ
  AuthZ -->|fresh revision| Redis
  AuthZ --> Route
  Runs --> AuthZ
  TW -->|GET fleets via Service scope| AuthZ
  Runs --> T
  TW --> T
```

### Ownership (adopted)

| Component | Responsibility |
|-----------|----------------|
| **Registry** | Fleet identity, membership edges, revision, audit — **sole source of truth** |
| **Hub** | AuthN, principal→agent mapping, AuthZ against Registry projection, routing |
| **Process** | Temporal run lifecycle only — **no independent roster** |
| **Redis / memory** | Projections of Registry — **never** authorize from unknown revision |

All Process HTTP (`/fleets/{id}/runs*`) goes through Hub AuthZ. Temporal may persist `fleet_id` + initiator as metadata for audit; that is **not** AuthZ. Worker `load_fleet` uses a **scoped** Service credential through the gateway.

---

## 2. Context (today → change)

| Today | Target |
|-------|--------|
| AuthZ reads in-memory fleets | AuthZ uses Registry projection + **revision** |
| List/get prefer Redis; can disagree with AuthZ | Same revision for read and AuthZ |
| Empty roster = open | Fail closed (`COOP_DEV_OPEN_FLEETS=1` for local only) |
| Runs: AuthN, no membership; path `fleet_id` ignored on signal/status | Membership layer; path `fleet_id` binding |
| Dual Fleet Rust types | One shared schema |
| Connect-only writes (implicit create) | Explicit `POST /fleets` + connect/PUT membership |
| Blanket Service/Admin bypass | **Scoped** Service/Admin only |

---

## 3. How fleets are created

### Today (as-built)

There is **no** `POST /fleets`. A fleet appears only as a side effect of connect:

```mermaid
sequenceDiagram
  participant Op as Operator / CI
  participant GW as Gateway
  participant Reg as Registry store

  Op->>GW: POST /agents/connect<br/>fleet_id=procurement + backend
  Note over GW: AuthZ agent.register High trust
  GW->>GW: ensure_ready(backend)
  alt fleet_id set
    GW->>Reg: ensure fleet id exists<br/>add agent as system member
    Note over Reg: create empty Fleet if missing<br/>then put_fleet
  else fleet_id omitted
    Note over GW: agent registered only<br/>no fleet created
  end
  GW-->>Op: ok + agent id
```

| Step | Behavior |
|------|----------|
| Who | High-trust principal (`gateway-service-key` / Admin / OIDC+mTLS) |
| Trigger | `POST /agents/connect` with optional `fleet_id` |
| Create | If `fleet_id` unknown → `Fleet::ensure_system_in` creates `{ id, agents: [connected] }` |
| Persist | Redis `put_fleet` when store configured; always update in-memory list |
| Id | Caller-chosen string (today unvalidated) — demos use `procurement` |
| Empty fleet | **Cannot** create a fleet with zero members via API |
| Env | `COOP_FLEETS_JSON` ignored — not a create path |

Typical bootstrap (`scripts/up.sh`):

```bash
# 1) (implicit) create fleet "procurement" + member agents-http
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"agents_http","base_url":"http://agents-stub:8080","auth_secret":"dev-secret","fleet_id":"procurement"}'

# 2) append mas / mcp onto the same fleet (same pattern)
```

Onboarding / Temporal does **not** create fleets; workflows only receive an existing `fleet_id`.

### Target (adopted)

Two explicit paths — **create fleet** vs **join membership** — both owned by Registry.

```mermaid
flowchart TD
  subgraph create [Create fleet]
    A[POST /fleets] --> B{id valid and free?}
    B -->|no| E1[400 / 409]
    B -->|yes| C[Fleet Active revision=1]
    C --> D[Audit fleet.created]
  end

  subgraph join [Add members]
    J1[PUT /fleets/id/members/agent] --> K[Edge active + revision++]
    J2[POST /agents/connect + fleet_id] --> K
    K --> L[Audit fleet.member.added]
  end

  C -.->|optional seed members in body| J1
  C --> Ready[Fleet ready for /a2a and runs]
  K --> Ready
```

| Path | Method | When to use |
|------|--------|-------------|
| **Explicit create** | `POST /fleets` | New pilot / company — create empty or pre-seeded Active fleet |
| **Connect-join** | `POST /agents/connect` + `fleet_id` | Register adapter and idempotently join (creates fleet **only if** product still allows implicit create — prefer explicit create first) |
| **Member upsert** | `PUT /fleets/{id}/members/{agent}` | Add / reactivate without reconnecting backend |

**`POST /fleets` (target contract)**

```http
POST /fleets
Authorization: Bearer <High trust — scoped Admin/Service>
If-Match: "0"   # optional; treat as create-only
Content-Type: application/json

{
  "id": "procurement",
  "name": "ProcureIQ",
  "members": [
    { "id": "agents-http", "kind": "adapter" }
  ]
}
```

| Field | Rule |
|-------|------|
| `id` | Required · `[a-z0-9-]{3,64}` · unique → else **409** |
| `name` | Optional display label |
| `members` | Optional seed list; each becomes an Active edge (agent need not be connected yet, or require connected — see open note) |
| AuthZ | High trust + create scope; **not** open to Operator demo keys |
| Result | `201` + fleet body with `revision: 1`, `status: Active` |
| Audit | `fleet.created` (+ `fleet.member.added` per seed) |

**Recommended bootstrap order (target)**

```text
1. POST /fleets          { id: procurement, name: ProcureIQ }
2. POST /agents/connect  { kind: agents_http, …, fleet_id: procurement }
3. POST /agents/connect  { kind: mas, …, fleet_id: procurement }
4. PUT  /fleets/…/members/agent-a   # gate actors if not connected as peers
```

| Policy (adopted) | Detail |
|------------------|--------|
| Who creates | Registry via High-trust scoped Admin/Service (or automated onboarding using that identity) |
| Implicit create on connect | **Deprecated**: connect to unknown `fleet_id` → **404** (fleet must exist). Migration: keep implicit create behind flag one release, then remove |
| Empty fleets | **Allowed** via `POST /fleets` with no members — AuthZ still fail-closed until members exist (except scoped Admin setup ops) |
| Idempotency | Re-`POST` same id → **409**; use `GET` + `PATCH` / member `PUT` instead |
| Process / Temporal | Never creates fleets; only consumes `fleet_id` |
| Tenant onboarding | May call `POST /fleets` as part of provision hop — still Registry AuthZ, not Process inventing roster |

**Open (narrow) on create:** whether seed `members` may reference agents not yet in the agent registry (allow dangling edges until connect) or must already exist — default lean: **allow dangling** so create-then-connect order works.

---

## 4. Data model (adopted)

Membership is an **edge** `(agent_id, fleet_id)`. API still returns `agents[]` projection.

```mermaid
erDiagram
  Fleet ||--o{ FleetMember : contains
  Fleet {
    string id PK
    string name
    string status
    uint revision
    datetime created_at
    datetime updated_at
  }
  FleetMember {
    string id PK
    string tenant
    string kind
    string status
    datetime joined_at
    datetime updated_at
  }
```

```text
Fleet {
  id: String,              // [a-z0-9-]{3,64} — identity only
  name: Option<String>,    // human label ("ProcureIQ"); not AuthZ identity
  status: Active | Suspended | Archived,
  revision: u64,
  agents: [FleetMember],   // projection
  created_at, updated_at
}

FleetMember {
  id: String,              // canonical agent id (edge key)
  tenant: Option<String>,  // roster label — not AuthZ until A2A tenant is researched
  kind: Option<String>,    // adapter | gate_actor (optional tag; no RBAC)
  status: Active | Suspended,
  joined_at, updated_at
}
```

- Canonical demo id: **`procurement`**.
- Agent may belong to **multiple** fleets.
- **No** roles, permissions, policy engines, nested fleets, or adapter-specific fields in v1.

### Redis (adopted)

Full key layout, Identity keys, audit, and migration: **[PLAN_REDIS.md](./PLAN_REDIS.md)**.

```text
coop:fleet:{id}                 HASH   metadata + revision + status
coop:fleet:{id}:member_ids      SET    agent ids
coop:fleet:{id}:member:{agent}  HASH   tenant, kind, status, timestamps
coop:index:fleets               SET
coop:index:agent_fleets:{agent} SET    reverse lookup (required)
```

Migrate from `coop:fleet:{id}:members` HASH: dual-read → dual-write → drop old path.

---

## 5. Authorization (adopted)

### Identities

| Kind | Rule |
|------|------|
| **Principal** | Authenticated security identity |
| **Agent** | Roster participant id — mapped from AuthN, **never** from untrusted body fields |
| **Service** | Infrastructure — **explicit scope** (fleet allow-list or fleet-bound key); **no** blanket “all fleets” |
| **Admin** | Administrative — also **scoped** |

```text
AuthorizationContext {
  principal_id: String,
  agent_id: Option<String>,
  principal_kind: PrincipalKind,
  fleet_id: Option<String>,
}
```

### Algorithm

```mermaid
flowchart TD
  A[Request] --> B[Authenticate]
  B --> C[Resolve principal → agent_id]
  C --> D{Fleet exists and Active?}
  D -->|no| Deny[Deny]
  D -->|yes| E{Caller active member OR scoped Service/Admin?}
  E -->|no| Deny
  E -->|yes| F{Route?}
  F -->|/a2a| G{Target active member of same fleet?}
  G -->|no| Deny
  G -->|yes| Allow[Allow]
  F -->|runs*| H{Process op allowed for this principal_kind + scope?}
  H -->|no| Deny
  H -->|yes| Allow
```

| Caller | Fleet | `/a2a` | `/fleets/{id}/runs*` | `GET /fleets*` |
|--------|-------|--------|----------------------|----------------|
| Scoped Service / Admin | in scope | allow | allow | allow |
| Principal, active member | Active | co-member with **active** target | allow if Process op OK | allow |
| Not member / suspended | Active | 403 | 403 | 403 if not member* |
| Any | Suspended / Archived / missing / empty | **deny** | **deny** | deny / empty |
| Dev open flag | empty | allow | allow | allow |
| Unauthenticated | any | 401 | 401 | **401 in prod** |

\*List may return only fleets the principal belongs to (or all for scoped Admin).

- Axum layer on `/fleets/{id}/*`; signal/status **require** path `fleet_id` match run metadata.
- `/a2a`: both caller and target must be **active** members of a shared **Active** fleet.

### Consistency (P0 — adopted)

| Rule | Decision |
|------|----------|
| Authority | Registry SoT; Redis/memory = projections |
| Version | Every fleet/member mutation increments `revision` |
| AuthZ | Refuse unknown/stale revision — sync refresh or **503** |
| Revocation | **Strong**: suspend takes effect before successful mutation response; subsequent AuthZ must see it |
| Redis down | **Fail closed** (no open AuthZ) |

---

## 6. Lifecycle (adopted)

| Fleet state | New `/a2a` / run starts | Existing Temporal runs | New signals |
|-------------|-------------------------|------------------------|-------------|
| Active | Membership rules | Continue | Current membership |
| Suspended | **Denied** | Continue unless explicitly stopped | **Denied** (or AuthZ current — deny if fleet suspended) |
| Archived | **Denied** | Read-only / history | Denied |

**Member suspend while run is live**

| Op | Behavior |
|----|----------|
| New hops / new runs | Deny |
| Signal | AuthZ against **current** membership (not frozen at start) |
| Status | Authenticated + read policy |
| Workflow engine | Continues — revocation ≠ cancel |

Reactivate member: **`PUT`** same path; audit retained.

---

## 7. API (adopted)

| Method | Path | Purpose |
|--------|------|---------|
| `GET` | `/fleets` | List (AuthN; filter by membership unless scoped Admin) |
| `GET` | `/fleets/{id}` | Roster (AuthN + member or scoped Admin) |
| `POST` | `/fleets` | Create — Registry, High trust |
| `PATCH` | `/fleets/{id}` | Metadata (`name`, status transitions) |
| `PUT` | `/fleets/{id}/members/{agent}` | Add / reactivate — **idempotent** |
| `DELETE` | `/fleets/{id}/members/{agent}` | Suspend — **idempotent** |
| `POST` | `/agents/connect` + `fleet_id` | Connect + optional join (kept) |
| `POST` | `/fleets/{id}/runs` | Start |
| `GET` | `/fleets/{id}/runs` | List runs (v1 include) |
| `GET` | `/fleets/{id}/runs/{run_id}` | Status |
| `POST` | `/fleets/{id}/runs/{run_id}/signal` | Signal |

Mutations: High trust + **`If-Match: "{revision}"`** → `412` / `409` on conflict.

### Audit (adopted)

```text
FleetAuditEvent {
  event_id, fleet_id, actor_id, action,
  target_agent_id?, previous_revision, new_revision,
  timestamp, request_id
}
```

`fleet.created` · `fleet.updated` · `fleet.suspended` · `fleet.member.added` · `fleet.member.suspended` · `fleet.member.reactivated`  

Atomic with mutation (or outbox). Application logs are not the audit trail.

---

## 8. Security invariants (must pass in CI)

| Case | Expect |
|------|--------|
| Empty roster (prod) | Deny |
| Missing / suspended / archived fleet | Deny |
| Suspended caller or target | Deny |
| Caller only on other fleet | 403 |
| Unauthenticated | 401 |
| Scoped Service/Admin | Allow only in declared scope |
| Blanket service key (no scope) | Deny |
| Dev open | Only with `COOP_DEV_OPEN_FLEETS=1` |
| Redis unavailable | No fail-open |
| Stale / unknown revision | No unauthorized access |
| Concurrent updates without `If-Match` | Reject or no lost update |
| Path fleet ≠ run fleet | Reject |
| Repeated PUT/DELETE member | Idempotent |

---

## 9. Decisions (closed)

| # | Decision | Choice | Rejected |
|---|----------|--------|----------|
| 1 | Membership authority | **Registry**; Redis/memory projections | Memory or Redis as independent SoT |
| 2 | Revocation | **Strong** before mutation success returns | Eventual-only without SLA |
| 3 | Fleet reads | **AuthN required in prod** on `GET /fleets*` | Open reads in prod |
| 4 | Service/Admin bypass | **Explicit scope only** | Today’s blanket bypass |
| 5 | Fleet suspend vs runs | Block new ops; execution continues unless stopped | Auto-cancel all workflows |
| 6 | Reactivate member | **Yes** via `PUT` | Hard-delete only |
| 7 | Multi-fleet agents | **Allowed** | One-fleet-per-agent enforced |
| 8 | Create fleet | **`POST /fleets`** Registry + High trust; empty OK | Env seed / open create |
| 8b | Implicit create on connect | **Deprecated** → 404 if fleet missing (flag during migrate) | Forever create-on-connect |
| 9 | `fleet_id` in A2A | **Coop AuthZ context** for now | Protocol field prerequisite |
| 10 | Signal AuthZ | **Current** membership | Freeze at workflow start |
| 11 | Membership API | **PUT/DELETE** resource | Body-only patch of full agents[] |
| 12 | Concurrency | **`If-Match` revision** from day one | Last-write-wins |
| 13 | Process roster | **None** — gateway AuthZ only | Process-side copy |
| 14 | Naming | Keep **fleet** | Rename now |

### Still open (narrow)

| Topic | Why still open |
|-------|----------------|
| Exact Service scope mechanism | Fleet-bound API key vs global key + fleet allow-list — pick in first AuthZ PR |
| A2A v1.0 card/RPC migration | Separate from Fleet; not a prerequisite |
| Spec meaning of interface `tenant` | Keep label until researched; never AuthZ from it until then |
| Gate-actor `kind` vs forever plain members | Tag with `kind=gate_actor` when useful; no separate allow-list in v1 |

---

## 10. Workstreams

### Hygiene

- [x] Canonical id `procurement`; validate `[a-z0-9-]{3,64}`
- [ ] README connect → `gateway-service-key`; scrub stale docs

### Safety

- [x] Invariant tests (core membership / lifecycle; expand §8 remaining cases)
- [x] Axum membership layer; fail closed; `COOP_DEV_OPEN_FLEETS` for local
- [x] Path `fleet_id` binding; scoped Service/Admin
- [x] AuthZ on Registry revision (sync refresh or 503)

### Model & store

- [x] Shared Fleet status / revision / name + member Active|Suspended (agents[] projection)
- [ ] Edge storage + reverse index + migration (`PLAN_REDIS` schema 2)
- [x] Revision bump on mutations; audit via structured logs (STREAM outbox later)

### Lifecycle API

- [x] `POST /fleets` create (validated id, optional seed members, audit)
- [x] Reject connect to unknown `fleet_id` when `COOP_ALLOW_IMPLICIT_FLEET_CREATE=0` (default still allows migrate)
- [x] `PATCH /fleets`; `PUT/DELETE …/members/{agent}`; connect-join kept
- [x] `If-Match` on all mutations
- [x] AuthN on `GET /fleets*` (from PLAN_AUTH_TRUST)

### Docs / BC

- [ ] Align [FLEET.md](./FLEET.md), [PROCESS.md](./PROCESS.md), [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md)

---

## 11. Non-goals (explicit)

- Deal counterparties in Fleet  
- `COOP_FLEETS_JSON`  
- `a2a-rust` / `ra2a` required for AuthZ  
- Hard-delete as first removal model  
- Fleet-per-backend, nested fleets, ABAC / per-member permissions  
- Tenant-based AuthZ before spec clarity  
- Process-side roster or second SoT  
- Premature A2A v1.0 as Fleet blocker  
- Fleet-specific DB or Temporal namespace per fleet  
