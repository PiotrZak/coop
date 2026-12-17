# PLAN — Redis hub structure

**Status:** target key layout + migration (companion to fleets + auth)  
**Companions:** [PLAN_FLEETS.md](./PLAN_FLEETS.md) · [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md)  
**As-built:** [STORE.md](./STORE.md) · [RESEARCH_FLEETS.md](./RESEARCH_FLEETS.md) · `crates/coop-store`

**Principle:** Redis holds **Identity directory** and **Registry projections**. It is never an independent AuthZ authority: Hub authorizes only against known, sufficiently fresh revisions. Fail closed when Redis is required and unavailable.

```text
Identity  →  coop:auth:*     principals · credentials · identity_revision · scoped grants
Registry  →  coop:fleet:*    fleet identity · membership edges · fleet revision
Registry  →  coop:agent:*    adapter registry (unchanged namespace)
Audit     →  coop:audit:*    fleet + auth security events (append)
```

Assurance is **computed at AuthN** from evidence — not persisted as a privilege field.  
Fleet membership is **never** inferred from `Principal.fleet_ids` (those are scoped Service/Admin grants only).

---

## 1. Purpose

| Redis is | Redis is not |
|----------|--------------|
| Persistence for Identity + Registry | Source of truth that bypasses Hub AuthZ |
| Revision-bearing projection for AuthZ | Soft cache of unknown age |
| Shared store across gateway replicas | Per-process second roster |
| Fail-closed dependency in prod (`COOP_REQUIRE_REDIS`) | Fail-open when empty / down |

### Ownership

| Namespace | BC | Enforced by |
|-----------|-----|-------------|
| `coop:auth:*` | Identity | Hub AuthN / permission pipeline |
| `coop:fleet:*` + indexes | Registry | Hub Fleet AuthZ |
| `coop:agent:*` + skill indexes | Registry | Connect / routing |
| `coop:audit:*` | Hub / Registry | Append on mutation + AuthZ decisions |

---

## 2. Today → target

| Today ([STORE.md](./STORE.md) / code) | Target |
|---------------------------------------|--------|
| `coop:fleet:{id}` HASH (`id`, `status`, `revision`, `created_at`) | Same + `name`, `updated_at` |
| `coop:fleet:{id}:members` HASH field→JSON `{tenant, role, status}` | Edge keys: `member_ids` SET + `member:{agent}` HASH; drop legacy `role` |
| No reverse agent→fleets index | `coop:index:agent_fleets:{agent}` SET (**required**) |
| Principal: `roles_json`, `fleet_ids_json`, no revision | + `identity_revision`; `fleet_ids` = **scoped grants** only; optional `permissions_json` later |
| Credential: api/mtls → `agent_id`, status | + optional `scopes_json` / fleet allow-list on credential |
| AuthZ can disagree with GET Redis | Same revision for read + AuthZ; refresh or **503** |
| `put_fleet` replace-all members hash | Atomic edge mutate + revision++ (+ audit) |
| Audit key exists (`coop:audit:log`) unused in flow | Structured append for fleet + identity mutations |

---

## 3. Key layout (adopted)

### 3.1 Identity — `coop:auth:*`

```text
coop:auth:principal:{principal_id}              HASH
coop:auth:principal:{principal_id}:credentials  SET     refs → api:{hash} | mtls:{subject}
coop:auth:credential:api:{sha256(key)}          HASH
coop:auth:credential:mtls:{subject}             HASH
coop:auth:index:principals                      SET
```

**Principal HASH fields**

| Field | Type | Rule |
|-------|------|------|
| `principal_id` | string | Canonical id (today often = `agent_id`; keep stable) |
| `agent_id` | string \| empty | Directory map; empty = human Admin / non-agent |
| `subject` | string | Optional issuer subject |
| `issuer` | string | `local-api-key` \| OIDC issuer \| `mtls` |
| `tenant_id` | string | Label only — not Fleet AuthZ |
| `roles_json` | JSON `[Role]` | Presets → permissions in code |
| `permissions_json` | JSON (optional) | Explicit grants when roles insufficient |
| `fleet_ids_json` | JSON `[string]` | **Scoped Service/Admin fleet allow-list** — not membership roster |
| `status` | `active` \| `disabled` | Identity revocation |
| `identity_revision` | u64 | Bump on roles / status / mapping / grant change |
| `created_at` / `updated_at` | ms epoch | |

**Credential HASH fields**

| Field | Type | Rule |
|-------|------|------|
| `principal_id` / `agent_id` | string | AuthN hot path → principal |
| `kind` | `api` \| `mtls` | |
| `label` | string | api only |
| `status` | `active` \| `disabled` \| `revoked` | |
| `scopes_json` | JSON (optional) | Credential-level fleet / permission scope (open: key vs allow-list — [PLAN_AUTH_TRUST §14](./PLAN_AUTH_TRUST.md)) |
| `created_at` | ms epoch | |

**AuthN path (unchanged shape)**

```text
Bearer key → SHA-256 → HGETALL coop:auth:credential:api:{hash}
  → principal_id → HGETALL coop:auth:principal:{id}
  → roles + fleet_ids (grants) + identity_revision
  → AssuranceLevel from evidence (not from HASH)
```

**Identity mutation invariants**

- Any change to status, roles, agent mapping, or scoped grants → `identity_revision++` before success response.
- Revoked credential / disabled principal must be visible to the next AuthN/AuthZ (strong).
- Do **not** store assurance or TrustScore on the principal.

---

### 3.2 Registry fleets — `coop:fleet:*`

```text
coop:fleet:{id}                 HASH   metadata + revision + status
coop:fleet:{id}:member_ids      SET    agent ids (active + suspended edges)
coop:fleet:{id}:member:{agent}  HASH   tenant, kind, status, timestamps
coop:index:fleets               SET
coop:index:agent_fleets:{agent} SET    reverse lookup (required)
```

**Fleet HASH fields**

| Field | Type | Rule |
|-------|------|------|
| `id` | string | `[a-z0-9-]{3,64}` |
| `name` | string | Optional display |
| `status` | `active` \| `suspended` \| `archived` | |
| `revision` | u64 | Monotonic; AuthZ freshness |
| `created_at` / `updated_at` | ms epoch | |

**Member HASH fields** (`coop:fleet:{id}:member:{agent}`)

| Field | Type | Rule |
|-------|------|------|
| `tenant` | string | Roster label only |
| `kind` | string | Optional `adapter` \| `gate_actor` — no RBAC |
| `status` | `active` \| `suspended` | |
| `joined_at` / `updated_at` | ms epoch | |

**Indexes**

| Key | Op |
|-----|-----|
| `coop:index:fleets` | `SADD` on create; keep on archive (filter by status on read) |
| `coop:index:agent_fleets:{agent}` | `SADD` on member add; `SREM` on hard-remove (v1 suspend keeps edge — still in SET until deleted) |

**Membership AuthZ read (hot path)**

```text
1. HGETALL coop:fleet:{id}           → status + revision
2. HGETALL coop:fleet:{id}:member:{caller}
3. (A2A) HGETALL …:member:{target}
4. Compare revision to Hub cache; if unknown/stale → refresh or 503
```

Reverse index supports “list fleets for principal” without scanning all fleets.

---

### 3.3 Agents — `coop:agent:*` (keep)

```text
coop:agent:{id}                 HASH
coop:agent:{id}:routes          HASH   skill → route JSON
coop:agent:{id}:secret          HASH/string  encrypted outbound
coop:index:agents               SET
coop:index:skill:{skill}        SET    agent ids
```

No structural change required for fleets/auth plans. Connect may join a fleet via Registry edge keys, not by rewriting agent HASH.

---

### 3.4 Audit — `coop:audit:*`

```text
coop:audit:log                  STREAM or LIST   append-only security / fleet events
# optional later:
coop:audit:fleet:{id}           STREAM           per-fleet slice
```

**Event payload (JSON)** — align [PLAN_FLEETS §7](./PLAN_FLEETS.md) / AuthZ decision audit:

```text
FleetAuditEvent | AuthAuditEvent {
  event_id, timestamp, request_id,
  actor_id, action,
  fleet_id?, target_agent_id?,
  previous_revision?, new_revision?,
  identity_revision?,
  denial_reason?          // on deny path
}
```

Actions: `fleet.created` · `fleet.updated` · `fleet.suspended` · `fleet.member.added` · `fleet.member.suspended` · `fleet.member.reactivated` · `identity.principal.updated` · `identity.credential.revoked` · `authz.denied` (optional sample).

Prefer **Redis STREAM** (`XADD`) over LIST for consumer groups / ops tooling. v1 may keep a single global stream.

---

### 3.5 Meta

```text
coop:meta:seeded                STRING   Identity seed marker (unchanged)
```

---

## 4. Atomic writes

Every Registry / Identity mutation that affects AuthZ must be **revision-atomic** with the data change (pipeline or Lua).

### Fleet member PUT (add / reactivate)

```text
MULTI / Lua:
  HSET fleet HASH status/name/updated_at, INCR revision (or SET revision = n+1)
  SADD member_ids agent
  HSET member:{agent} fields…
  SADD index:agent_fleets:{agent} fleet_id
  SADD index:fleets fleet_id
  XADD audit …
EXEC
→ return new revision (If-Match / response ETag)
```

### Fleet member DELETE (suspend)

```text
  HSET member:{agent} status=suspended, updated_at
  INCR fleet revision
  # keep member_ids + reverse index (edge retained)
  XADD audit fleet.member.suspended
```

### Principal grant / disable

```text
  HSET principal … fleet_ids_json / status / roles_json
  INCR identity_revision
  XADD audit …
```

**Rules**

| Rule | Detail |
|------|--------|
| `If-Match` | Client sends current `revision`; mismatch → 412 / 409 |
| Strong revocation | Mutation response completes only after Redis write visible |
| Redis down | No fail-open AuthZ (`COOP_REQUIRE_REDIS=1`) |
| Hub cache | May cache fleet by `(id, revision)`; miss/stale → reload or 503 |

---

## 5. Migration

### Phase A — dual-read fleets

1. Write **new** edge keys + keep writing legacy `coop:fleet:{id}:members`.
2. Read: prefer `member_ids` + `member:*`; if missing, fall back to `:members` HASH.
3. Backfill reverse index `agent_fleets` from existing members.
4. Ensure fleet HASH always has `revision` (default `1` if absent — already in code).

### Phase B — dual-write stop legacy

1. Writes only to edge keys.
2. Reads only edge keys.
3. `DEL coop:fleet:{id}:members` per fleet after verify.

### Phase C — Identity fields

1. Add `identity_revision` (default `0` / `1` on read if missing).
2. Document `fleet_ids_json` as scoped grants; stop any code path that treats it as roster.
3. Optional: `scopes_json` on credentials when Service scope encoding is chosen.
4. Wire audit `XADD` on identity + fleet mutations.

### Phase D — AuthZ alignment

1. Hub AuthZ loads fleet + revision from Redis (or revision-checked cache).
2. Remove memory-only AuthZ that can disagree with GET.
3. CI invariants from [PLAN_FLEETS §8](./PLAN_FLEETS.md) + [PLAN_AUTH_TRUST §12](./PLAN_AUTH_TRUST.md).

```mermaid
flowchart LR
  A[Phase A dual-read] --> B[Phase B drop :members]
  B --> C[Phase C identity_revision + grants]
  C --> D[Phase D revision-aware AuthZ]
```

---

## 6. What stays out of Redis (this plan)

| Concern | Where |
|---------|--------|
| AssuranceLevel | Computed from AuthN evidence |
| Temporal run artifacts / A2A answers | [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md) / optional Iris |
| Lindle contracts / Neo4j | Outside Coop |
| JWT access tokens | Not stored |
| Redis Iris product | [REDIS_IRIS.md](./REDIS_IRIS.md) — not hub AuthN/Z keys |

---

## 7. Workstreams

### Keys & store

- [ ] Extend `crates/coop-store/src/keys.rs` — `fleet_member_ids`, `fleet_member`, `index_agent_fleets`, audit stream helper
- [ ] `FleetStore`: edge put/get/list; reverse index; stop replace-all JSON members HASH
- [ ] Migration dual-read → dual-write → drop `:members`
- [ ] Principal HASH: persist `identity_revision`; clarify `fleet_ids` as grants
- [ ] Audit `XADD` on fleet + identity mutations

### AuthZ consumers

- [ ] Hub membership checks read edge keys + revision
- [ ] Same revision for `GET /fleets*` and AuthZ
- [ ] Stale/unknown revision → refresh or 503
- [ ] Scoped Service/Admin: grants from principal/credential — never blank allow-all

### Docs

- [ ] Update [STORE.md](./STORE.md) to target layout (point here until cut over)
- [ ] Keep [PLAN_FLEETS](./PLAN_FLEETS.md) § Redis as summary; this doc owns detail
- [ ] Link from [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md)

---

## 8. Decisions (closed)

| # | Decision | Choice |
|---|----------|--------|
| 1 | Fleet membership storage | Edge SET + per-member HASH |
| 2 | Reverse index | Required `coop:index:agent_fleets:{agent}` |
| 3 | Legacy `:members` HASH | Migrate then delete |
| 4 | `Principal.fleet_ids` in Redis | Scoped grants only — not roster |
| 5 | Assurance in Redis | **No** — compute at AuthN |
| 6 | Fleet / identity revision | Persist on HASH; AuthZ revision-aware |
| 7 | Audit | Redis STREAM append; atomic with mutation |
| 8 | Agents namespace | Unchanged |
| 9 | Authority | Registry/Identity via Hub; Redis = persistence / projection |

### Still open (narrow)

| Topic | Options |
|-------|---------|
| Service scope encoding | Credential `scopes_json` vs principal `fleet_ids_json` allow-list (same open as Auth plan) |
| Suspended member in reverse SET | Keep (edge retained) vs remove until reactivated |
| Audit retention | Unbounded STREAM vs maxlen / external sink |
| `principal_id` ≠ `agent_id` keying | Keep agent-keyed keys for now vs rename to `principal:{id}` with alias |

---

## 9. Non-goals

- Redis as second AuthZ engine or policy store  
- Storing TrustScore / assurance on principals  
- Moving roster into Identity keys  
- Iris / result-store schemas in this plan  
- Per-fleet Redis DB or Temporal namespace  

---

## 10. References

- As-built research: [RESEARCH_FLEETS.md](./RESEARCH_FLEETS.md) § Persistence  
- Fleet model: [PLAN_FLEETS.md](./PLAN_FLEETS.md) §4  
- Auth contract: [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md) §3–8  
- Current store overview: [STORE.md](./STORE.md)  
- Code: `crates/coop-store/src/keys.rs`, `fleets.rs`, `auth/`  
