# PLAN — Redis hub structure

**Status:** adopted target layout (full hub redesign)  
**Companions:** [PLAN_FLEETS.md](./PLAN_FLEETS.md) · [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md) · [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md)  
**As-built:** [STORE.md](./STORE.md) · `crates/coop-store`

**Principle:** One Redis DB holds everything the Hub needs for Identity, Registry, AuthZ freshness, audit, and hop/run artifacts. Redis is **persistence / projection**, never an AuthZ engine of its own. Hub authorizes only against known revisions. Fail closed when Redis is required and down.

```text
coop:auth:*     Identity     principals · credentials · scoped grants · identity_revision
coop:fleet:*    Registry     fleets · membership edges · fleet_revision
coop:agent:*    Registry     adapters · routes · skills SET · encrypted secrets
coop:result:*   Hub          A2A hop answers (no secrets)
coop:run:*      Hub          Temporal run metadata + artifact refs
coop:audit:*    Hub          security / fleet / identity events (STREAM)
coop:index:*    shared       reverse lookups (agents, fleets, …) — **not** skills
coop:meta:*     ops          seed markers, schema version
```

| Store | Do not store |
|-------|----------------|
| Principals, credentials, scoped fleet grants | Assurance / TrustScore (compute at AuthN) |
| Fleet roster edges + revision | Membership inferred from `Principal.fleet_ids` |
| Agent registry + routes + outbound secrets (encrypted) | Raw Bearer / MCP shared secrets in result payloads |
| A2A results + Temporal run refs | Lindle contracts / Neo4j SoT |
| Append-only audit | JWT access tokens as durable identity |

---

## 1. Map (everything)

```mermaid
flowchart TB
  subgraph idn [Identity — coop:auth]
    P[principal HASH]
    C[credential HASH]
    G[grant fleets SET]
    P --- C
    P --- G
  end

  subgraph reg [Registry]
    A[agent HASH + routes + secret]
    F[fleet HASH]
    M[member edge HASH]
    A -.->|connect-join| M
    F --- M
  end

  subgraph hub [Hub artifacts]
    R[result HASH]
    W[run HASH + artifact refs]
    AU[audit STREAM]
  end

  P -->|AuthN| HubAuth[Hub AuthZ]
  G -->|scoped Admin/Service| HubAuth
  F -->|revision + membership| HubAuth
  M --> HubAuth
  HubAuth -->|allow| A
  HubAuth -->|allow| R
  HubAuth -->|allow| W
  F -.-> AU
  P -.-> AU
```

### Ownership

| Prefix | BC | Writers | Readers |
|--------|-----|---------|---------|
| `coop:auth:*` | Identity | Identity admin / seed / connect key mint | AuthN hot path |
| `coop:fleet:*` | Registry | Fleet CRUD / connect-join | AuthZ + `GET /fleets*` |
| `coop:agent:*` | Registry | `POST /agents/connect` | Routing |
| `coop:result:*` | Hub | After `/a2a` dispatch | `GET /results*` (AuthZ) |
| `coop:run:*` | Hub / Process via Hub | Worker or gateway after run ops | `GET /fleets/{id}/runs*` |
| `coop:audit:*` | Hub | Every security-relevant mutation + sampled denies | Ops / compliance |
| `coop:index:*` | shared | Same writers as entity | List / reverse lookup |
| `coop:meta:*` | ops | Bootstrap | Bootstrap |

---

## 2. Today → redesign

| Area | As-built | Redesign |
|------|----------|----------|
| Fleet members | One HASH `…:members` field→JSON | Edge: `member_ids` SET + `member:{agent}` HASH |
| Agent→fleets | Missing | `coop:index:agent_fleets:{agent}` SET |
| Principal grants | `fleet_ids_json` blob | `coop:auth:principal:{id}:fleet_grants` SET (+ keep JSON only as migration mirror) |
| Identity freshness | Not persisted | `identity_revision` on principal |
| Credentials | api + mtls | + `oidc:{iss}:{sub}` (or jwt subject key) when OIDC lands |
| Credential scope | None | Optional `scopes_json`; fleet allow-list prefers principal grant SET |
| Audit | Dead key `coop:audit:log` | STREAM `coop:audit:events` |
| Results / runs | Not stored | `coop:result:*` + `coop:run:*` (Option A) |
| Schema | Implicit | `coop:meta:schema` = `2` |

---

## 3. Identity — `coop:auth:*`

```text
coop:auth:principal:{id}                         HASH
coop:auth:principal:{id}:credentials             SET     api:{hash} | mtls:{subject} | oidc:{iss}:{sub}
coop:auth:principal:{id}:fleet_grants            SET     fleet ids (Service/Admin scope only)
coop:auth:credential:api:{sha256(raw_key)}       HASH
coop:auth:credential:mtls:{subject}              HASH
coop:auth:credential:oidc:{issuer_hash}:{sub}    HASH     (when OIDC enabled)
coop:auth:index:principals                       SET
coop:auth:index:agent_principal:{agent_id}       STRING   principal_id  (reverse map; optional if 1:1)
```

### Principal HASH

| Field | Rule |
|-------|------|
| `id` | Canonical principal id (Redis key suffix) |
| `agent_id` | Directory map to Registry agent; empty = human / non-agent |
| `tenant_id` | Label only — never Fleet AuthZ |
| `roles_json` | `[Role]` presets → permissions in code |
| `permissions_json` | Optional explicit permissions beyond roles |
| `status` | `active` \| `disabled` |
| `identity_revision` | u64 — bump on roles, status, mapping, grants, credential link changes |
| `created_at` / `updated_at` | ms epoch |

**Do not** store assurance, TrustScore, or fleet **membership** on the principal.  
`fleet_grants` SET = explicit scoped bypass for Service/Admin only ([PLAN_AUTH_TRUST](./PLAN_AUTH_TRUST.md)).

### Credential HASH

| Field | Rule |
|-------|------|
| `principal_id` | AuthN → principal |
| `kind` | `api` \| `mtls` \| `oidc` |
| `label` | Human label (api) |
| `status` | `active` \| `disabled` \| `revoked` |
| `scopes_json` | Optional tighter credential scopes; if set, intersect with principal grants |
| `created_at` / `revoked_at` | |

### AuthN hot path

```text
Bearer key
  → SHA-256
  → HGETALL coop:auth:credential:api:{hash}     # status must be active
  → HGETALL coop:auth:principal:{principal_id}  # status + roles + identity_revision
  → SMEMBERS …:fleet_grants                     # scoped fleets (Admin/Service)
  → AssuranceLevel from evidence method only
```

### Mutations (atomic)

Any change to status, roles, `agent_id` map, grant SET, or credential status → `identity_revision++` + `XADD` audit in the same pipeline/Lua before success response.

---

## 4. Registry fleets — `coop:fleet:*`

```text
coop:fleet:{id}                    HASH     id, name, status, revision, created_at, updated_at
coop:fleet:{id}:member_ids         SET      agent ids with an edge (active or suspended)
coop:fleet:{id}:member:{agent}     HASH     tenant, kind, status, joined_at, updated_at
coop:index:fleets                  SET
coop:index:agent_fleets:{agent}    SET      fleet ids (required reverse index)
```

### Fleet HASH

| Field | Rule |
|-------|------|
| `id` | `[a-z0-9-]{3,64}` |
| `name` | Optional display |
| `status` | `active` \| `suspended` \| `archived` |
| `revision` | u64 — AuthZ freshness; `If-Match` |
| `created_at` / `updated_at` | ms epoch |

### Member edge HASH

| Field | Rule |
|-------|------|
| `tenant` | Roster label only |
| `kind` | Optional `adapter` \| `gate_actor` — no RBAC |
| `status` | `active` \| `suspended` |
| `joined_at` / `updated_at` | |

Suspend = set edge `status=suspended`, bump fleet `revision`, **keep** edge in `member_ids` and reverse SET. Hard-delete is non-goal for v1.

### AuthZ membership read

```text
HGETALL coop:fleet:{id}                    → Active? revision?
HGETALL coop:fleet:{id}:member:{caller}    → active?
(+ A2A) …:member:{target}                  → active?
Hub cache key = (fleet_id, revision); stale/unknown → refresh or 503
```

Scoped Service/Admin: skip co-membership only if `fleet_id ∈ fleet_grants` (and role allows the op).

---

## 5. Registry agents — `coop:agent:*`

```text
coop:agent:{id}                 HASH     id, kind, base_url, auth_style, health_path,
                                         default_tenant_id, priority,
                                         required, enabled, mcp_fleet_id, mcp_for_agent,
                                         created_at, updated_at
coop:agent:{id}:skills          SET      skill ids owned by this agent
coop:agent:{id}:routes          HASH     skill → route JSON (HTTP adapters)
coop:agent:{id}:secret          STRING   ciphertext (COOP_SECRETS_KEK)
coop:index:agents               SET
```

**Skills stay under the agent** — no global `coop:index:skill:*`. Routing loads agents and matches `skills` / `routes` in memory.

Connect flow writes agent keys, then optionally a fleet **member edge** (fleet must exist — [PLAN_FLEETS](./PLAN_FLEETS.md)). Never treat agent existence as membership.

**Legacy (delete on migrate):** `skills_json` HASH field · `coop:index:skill:{skill}` ZSET.

---

## 6. Results & runs — `coop:result:*` / `coop:run:*`

Adopt **Option A** from [TODO_RESULT_STORE](./TODO_RESULT_STORE.md) inside this hub layout. Iris remains optional later for memory/Lens only ([REDIS_IRIS.md](./REDIS_IRIS.md)).

```text
coop:result:{task_id}                      HASH
coop:result:index:by_agent:{agent_id}      ZSET   score=ts → task_id
coop:result:index:by_fleet:{fleet_id}      ZSET   score=ts → task_id

coop:run:{workflow_id}                     HASH
coop:run:{workflow_id}:artifacts           HASH   stage → task_id or small JSON summary
coop:run:index:by_fleet:{fleet_id}         ZSET   score=ts → workflow_id
```

### Result HASH

| Field | Rule |
|-------|------|
| `task_id` | Coop / A2A task id |
| `fleet_id` | AuthZ boundary for reads |
| `skill` / `target_agent` | |
| `principal_id` / `agent_id` | Caller attribution |
| `status` | `ok` \| `error` \| … |
| `assurance` | Snapshot at decision time (audit only — not a grant) |
| `identity_revision` / `fleet_revision` | Snapshot |
| `artifact_json` | Response body / tool result — **no secrets** |
| `created_at` | ms; optional TTL via `COOP_RESULT_TTL_SECS` |

### Run HASH

| Field | Rule |
|-------|------|
| `workflow_id` | Temporal |
| `fleet_id` | Required |
| `status` | Running / completed / … |
| `initiated_by_principal` / `initiated_by_agent` | Attribution only |
| `authorization_revision` | Audit snapshot — not a permanent grant |
| `updated_at` | |

Reads go through Hub AuthZ (fleet membership or scoped grant). Process does not expose a bypass route.

---

## 7. Audit — `coop:audit:*`

```text
coop:audit:events               STREAM   maxlen ~ approximate (ops-tuned)
```

**Fields per `XADD`:** `event_id`, `ts`, `request_id`, `actor_id`, `action`, `fleet_id?`, `target_agent_id?`, `prev_rev?`, `new_rev?`, `identity_revision?`, `denial_reason?`, `payload_json?`.

| Action examples |
|-----------------|
| `fleet.created` · `fleet.updated` · `fleet.suspended` |
| `fleet.member.added` · `fleet.member.suspended` · `fleet.member.reactivated` |
| `identity.principal.updated` · `identity.credential.revoked` |
| `agent.connected` |
| `authz.denied` (sample / always for High-assurance ops — product choice) |

Write audit in the **same** pipeline as the mutation when the mutation is security-relevant.

---

## 8. Meta & schema

```text
coop:meta:seeded                STRING   "1" after Identity demo seed
coop:meta:schema                STRING   "2"  ← this redesign
```

Bootstrap: if `schema` missing or `< 2`, run migrator (dual-read / backfill) then set `2`.

---

## 9. Full key cheat sheet

```text
# Identity
coop:auth:principal:{id}                              HASH
coop:auth:principal:{id}:credentials                  SET
coop:auth:principal:{id}:fleet_grants                 SET
coop:auth:credential:api:{key_hash}                   HASH
coop:auth:credential:mtls:{subject}                   HASH
coop:auth:credential:oidc:{issuer_hash}:{sub}         HASH
coop:auth:index:principals                            SET
coop:auth:index:agent_principal:{agent_id}            STRING

# Fleets
coop:fleet:{id}                                       HASH
coop:fleet:{id}:member_ids                            SET
coop:fleet:{id}:member:{agent}                        HASH
coop:index:fleets                                     SET
coop:index:agent_fleets:{agent}                       SET

# Agents
coop:agent:{id}                                       HASH
coop:agent:{id}:skills                                SET
coop:agent:{id}:routes                                HASH
coop:agent:{id}:secret                                STRING
coop:index:agents                                     SET

# Results / runs
coop:result:{task_id}                                 HASH
coop:result:index:by_agent:{agent_id}                 ZSET
coop:result:index:by_fleet:{fleet_id}                 ZSET
coop:run:{workflow_id}                                HASH
coop:run:{workflow_id}:artifacts                      HASH
coop:run:index:by_fleet:{fleet_id}                    ZSET

# Audit / meta
coop:audit:events                                     STREAM
coop:meta:seeded                                      STRING
coop:meta:schema                                      STRING
```

**Legacy (delete after migrate):** `coop:fleet:{id}:members` · `coop:audit:log` · principal `fleet_ids_json` as sole grant source · `coop:index:skill:*` · agent `skills_json`.

---

## 10. Atomic write recipes

### Fleet member PUT

```text
WATCH fleet HASH (If-Match revision) or Lua compare
HSET fleet … updated_at; INCR revision
SADD member_ids agent
HSET member:{agent} …
SADD index:agent_fleets:{agent} fleet_id
SADD index:fleets fleet_id
XADD audit:events fleet.member.added|reactivated
→ return new revision
```

### Fleet member suspend

```text
HSET member:{agent} status=suspended
INCR fleet revision
XADD audit fleet.member.suspended
# keep member_ids + reverse index
```

### Principal grant add

```text
SADD principal:{id}:fleet_grants fleet_id
HINCRBY principal identity_revision 1
HSET principal updated_at
XADD audit identity.principal.updated
```

### Credential revoke

```text
HSET credential status=revoked
HINCRBY principal identity_revision 1
XADD audit identity.credential.revoked
```

### Result put (after /a2a)

```text
HSET result:{task_id} …
ZADD result:index:by_agent / by_fleet
# best-effort unless COOP_REQUIRE_REDIS; never block AuthZ path on result write failure in v1 soft mode
```

| Rule | Detail |
|------|--------|
| `If-Match` | Fleet mutations — 412 / 409 on revision mismatch |
| Strong revocation | Identity + fleet changes visible before HTTP success |
| Redis down | AuthZ / Identity **fail closed** in prod |
| Hub cache | `(entity, revision)` only |

---

## 11. Migration

| Phase | Work |
|-------|------|
| **0** | Set `coop:meta:schema` aspirationally; implement new key helpers in `coop-store` |
| **1 Fleets** | Dual-write edge keys + legacy `:members`; dual-read prefer edges; backfill `agent_fleets` |
| **2 Fleets cut** | Read/write edges only; `DEL …:members` |
| **3 Identity** | Persist `identity_revision`; copy `fleet_ids_json` → `fleet_grants` SET; dual-read grants |
| **4 Identity cut** | Grants SET authoritative; drop reliance on JSON blob |
| **5 Audit** | `XADD coop:audit:events`; stop using LIST key |
| **6 Results** | `ResultStore` / `RunStore` layers; wire hub + worker writers |
| **7 AuthZ** | Single revision-aware path for GET + membership; CI invariants |

```mermaid
flowchart LR
  P0[schema helpers] --> P1[fleet dual]
  P1 --> P2[fleet cut]
  P2 --> P3[identity dual]
  P3 --> P4[identity cut]
  P4 --> P5[audit stream]
  P5 --> P6[results/runs]
  P6 --> P7[AuthZ one path]
```

---

## 12. `coop-store` modules (target)

| Module | Keys |
|--------|------|
| `auth` | principals, credentials, fleet_grants |
| `fleets` | fleet HASH, edges, reverse index |
| `agents` | agent, skills SET, routes, secret |
| `results` | result + indexes |
| `runs` | run + artifacts + indexes |
| `audit` | STREAM append helper |
| `migrate` | schema 1→2 backfill |
| `keys` | single layout source of truth |

---

## 13. Decisions (closed)

| # | Decision | Choice |
|---|----------|--------|
| 1 | One Redis DB for hub | Yes — auth, registry, results, runs, audit |
| 2 | Fleet membership | Edge SET + per-member HASH |
| 3 | Reverse fleet index | Required |
| 4 | Service/Admin fleet scope | Principal `fleet_grants` SET (credential scopes optional intersect) |
| 5 | Assurance in Redis | **No** (snapshot on result/audit only) |
| 6 | Results | Native `coop:result:*` / `coop:run:*` (Iris optional later) |
| 7 | Audit | STREAM `coop:audit:events` |
| 8 | Schema marker | `coop:meta:schema` = `2` |
| 9 | Prefix rename (`auth`→`id`) | **No** — keep `coop:auth:*` |
| 10 | Suspended members in reverse SET | **Keep** until hard-delete exists |
| 11 | Missing fleet HTTP | **403** (no enumeration) — aligns Auth plan |

### Still open (narrow)

| Topic | Default lean |
|-------|----------------|
| `COOP_RESULT_TTL_SECS` | 30d in prod; unset = no TTL in dev |
| Audit `MAXLEN` | `~100000` approximate until external sink |
| OIDC credential key shape | `oidc:{sha256(iss)}:{sub}` |
| Result write durability | Soft best-effort until product requires hard |

---

## 14. Non-goals

- Redis as policy / ABAC engine  
- Storing assurance as authority  
- Roster inside Identity keys  
- Replacing Lindle SoT  
- Per-fleet Redis DB or Temporal namespace  
- Intent-router / Iris replacing Hub AuthZ  

---

## 15. Workstreams

- [x] Agents: skills nested under `coop:agent:{id}:skills`; drop global `coop:index:skill:*`
- [x] `keys.rs` — full cheat-sheet helpers + deprecate `fleet_members`
- [x] `FleetStore` edges + reverse index + migrator phase 1–2
- [x] `AuthStore` — `identity_revision`, `fleet_grants` SET, grant helpers
- [x] `audit` module — `XADD` on fleet/identity mutations
- [x] `results` + `runs` modules + hub / gateway run-start write hooks
- [x] Hub AuthZ — revision-aware Redis path (`sync_fleets` → edges; fail-closed when Redis required)
- [x] Update [STORE.md](./STORE.md) as-built section when phases land
- [x] CI: hub fleet deny cases + `coop-tests` `redis_plan` (edges, grants, results/runs, schema) when Redis URL set

---

## 16. References

- [PLAN_FLEETS.md](./PLAN_FLEETS.md) · [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md)  
- [STORE.md](./STORE.md) · [RESEARCH_FLEETS.md](./RESEARCH_FLEETS.md)  
- [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) · [REDIS_IRIS.md](./REDIS_IRIS.md)  
- Code: `crates/coop-store`  
