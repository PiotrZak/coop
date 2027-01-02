# Security, Identity, Fleets & Store

Covers **Identity**, **Assurance vs Authority**, **Identity provisioning**, **Fleet ACL/lifecycle**, **Redis hub store (`schema=2`)**, and **Redis Iris evaluation**.

---

## 1. Identity, Assurance & Authorization

**Three non-negotiable rules:**
1. **Proof never grants authority.** Roles never raise assurance; strong AuthN never adds permissions.
2. **Authority never implies Fleet membership.** No role (Admin/Service) bypasses fleet membership without an explicit scoped grant (`fleet_grants`).
3. **Evaluate AuthZ at the operation boundary.** Connections, old workflow metadata, or cached unknown-revision rosters are not grants.

```text
Authorized = Authenticated ∧ IdentityValid ∧ PermissionGranted
             ∧ AssuranceSufficient ∧ FleetMembershipValid
             ∧ TargetMembershipValid (A2A only)
```

| Concept | Answers | Source |
|---------|---------|--------|
| **Identity** | Who authenticated? (`principal_id`, optional canonical `agent_id`) | Identity BC directory (never body/unverified claims) |
| **Assurance** | How strong is proof? (`Low` \| `Medium` \| `High`) | AuthN method only |
| **Authority** | Which permissions? (`resource:verb`) | Roles preset + explicit grants |
| **Fleet** | Where may they act? | Registry (revision-aware edges) |

Legacy `TrustScore` mixed role floor and proof bump; new code uses `AssuranceLevel` + permissions.

### Method → assurance

| Method | Assurance | Notes |
|--------|-----------|-------|
| SharedSecret (API key) | **Low** | SHA-256 hashed at rest; never role-boosted |
| OAuth2 access token | Depends | Validate `iss`/`aud`/`sub`/`exp`; map via directory |
| OIDC | Medium / High | Validated ID token + `acr`/`auth_time` |
| mTLS | **High** | Validated cert + directory binding + trusted proxy only |

Conflicting credentials for different subjects are **rejected**. Trusted reverse proxies only for mTLS headers (strip client-supplied copies).

### Permission & assurance matrix

| Endpoint | AuthN | Permission + min assurance | Fleet check |
|----------|-------|---------------------------|-------------|
| `GET /fleets` | Required (prod) | `fleet:read` (Medium*) | Filtered by membership / grants |
| `GET /fleets/{id}` | Required (prod) | `fleet:read` (Medium*) | Member or scoped admin grant |
| `POST /fleets` | Required | `fleet:create` + High | N/A |
| `PATCH /fleets/{id}` | Required | `fleet:manage` + High | Explicit admin grant |
| `PUT/DELETE /fleets/{id}/members/{agent}` | Required | `fleet:member.manage` + High | Explicit admin grant |
| `POST /agents/connect` | Required | `agent:register` + High | Existing fleet (unless implicit create flag on) |
| `POST /a2a` | Required | skill scope + min assurance | Caller & target active co-members |
| `POST /fleets/{id}/runs` | Required | `fleet:run.start` + Medium | Active member or scoped service grant |
| `POST /fleets/{id}/runs/{run_id}/signal` | Required | `fleet:run.signal` + Medium | Active member; path `fleet_id` matches run |
| `GET /fleets/{id}/runs/{run_id}` | Required | `fleet:run.read` + Medium | Active member or admin grant |

\*Local dev demos use `COOP_DEV_ASSURANCE_RELAX=1` so SharedSecret Service/Admin can satisfy High mins. Never enable in prod.

### Denial & revocation

- **Revocation:** Principal disable / credential revoke bumps `identity_revision`; fleet/member suspend bumps fleet `revision`. Changes are visible before mutation response returns. Redis/Identity outage fails closed (**503**).
- **HTTP codes:** `401` missing/invalid AuthN · `403` permission/assurance/non-member/suspended/missing fleet (no enumeration) · `409`/`412` stale `If-Match` · `503` auth/store dependency down.
- **Structured `DenialReason`:** `Unauthenticated`, `PrincipalDisabled`, `CredentialInvalid`, `IdentityMappingMissing`, `PermissionDenied`, `AssuranceInsufficient`, `FleetNotFound`, `FleetSuspended`, `NotFleetMember`, `TargetNotFleetMember`, `StaleAuthorizationState`.
- **CI invariants:** `permissions(reader) == permissions(reader + mTLS)` · `assurance(admin + SharedSecret) == Low` · no blanket Service bypass · forged body `agent_id` ignored · suspended/missing/foreign fleet denied · signal after member revoke denied · Redis down fails closed.

### Identity provisioning API (Admin only, Redis required)

Mutations require `policy:write` + High assurance (Service does **not** grant `policy:write`). Plaintext API keys are returned **once** and stored as SHA-256 only. Every mutation increments `identity_revision` and appends audit.

| Method | Path | Scope | Purpose |
|--------|------|-------|---------|
| `POST` | `/identity/principals` | `policy:write` | Create principal |
| `GET` | `/identity/principals/{id}` | `audit:read` | Fetch principal (no secrets) |
| `PATCH` | `/identity/principals/{id}` | `policy:write` | Update roles / status / `fleet_ids` |
| `POST` | `/identity/principals/{id}/credentials/api` | `policy:write` | Mint API key (plaintext once) |
| `POST` | `/identity/credentials/api/{hash}/revoke` | `policy:write` | Revoke API key |

OIDC/mTLS binding stays external. No API-key mint on `POST /agents/connect` yet.

---

## 2. Fleets (Registry BC)

A **Fleet** is a named trust boundary and membership ACL for one company/pilot (not per backend). Counterparties A/B live only on Lindle contracts.

```text
Fleet id "procurement" (name "ProcureIQ")
  agents-http · mas · mcp-lindle · pipeworx · procurement-orchestrator
  mcp-enterprise-proc · mcp-zavora-proc · mcp-zavora-supplier
```

### Model & lifecycle

- `Fleet { id: [a-z0-9-]{3,64}, name?, status: Active|Suspended|Archived, revision: u64, agents: [FleetMember], created_at, updated_at }`
- `FleetMember { id, tenant? (label only), kind?: adapter|gate_actor, status: Active|Suspended, joined_at, updated_at }`
- Systems-only (`FleetRole::System`; legacy JSON `"agent"` deserializes as `system`). Multi-fleet membership allowed.
- **Suspend semantics:** Suspended/archived fleet or suspended member blocks new `/a2a`, starts, and signals immediately; existing Temporal workflows keep running (revocation ≠ cancel). Reactivate via `PUT`.
- **Concurrency:** All mutations require `If-Match: "{revision}"` → `409`/`412` on conflict.
- **Creation:** Prefer explicit `POST /fleets` then `POST /agents/connect` / `PUT …/members/{agent}`. Implicit create-on-connect is deprecated (`COOP_ALLOW_IMPLICIT_FLEET_CREATE=0` returns 404 for unknown fleet; default still `1` during migration). `COOP_FLEETS_JSON` is ignored.
- **As-built note:** `coop-domain::Fleet` and `coop_temporal::domain::Fleet` are separate structs (Temporal projects `GET /fleets/{id}` JSON via `Fleet::from_json` and enforces `allows_member(actor)`). Keep JSON compatibility when evolving.

---

## 3. Redis Hub Store (`coop-store`, `schema=2`)

One Redis DB persists hub state (**not** a product named "Iris", and **not** Redis Iris). Set `COOP_REQUIRE_REDIS=1` in prod.

**Modules:** `config` · `connectivity` · `auth` · `agents` · `fleets` · `results` · `runs` · `audit` · `migrate` · `keys` · `bootstrap`. Planned overlay work adds graph and overlay records; proposed keys are in [LANGGRAPH_PLAN.md](./LANGGRAPH_PLAN.md).

### Key layout cheat sheet

```text
# Identity
coop:auth:principal:{id}                         HASH     id, agent_id, tenant_id, roles_json, permissions_json, status, identity_revision, timestamps
coop:auth:principal:{id}:credentials             SET      api:{hash} | mtls:{subject} | oidc:{issuer_hash}:{sub}
coop:auth:principal:{id}:fleet_grants            SET      scoped Service/Admin fleet ids
coop:auth:credential:api:{sha256(raw_key)}       HASH     principal_id, kind, label, status, scopes_json?, timestamps
coop:auth:credential:mtls:{subject}              HASH
coop:auth:credential:oidc:{issuer_hash}:{sub}    HASH     (when OIDC enabled)
coop:auth:index:principals                       SET
coop:auth:index:agent_principal:{agent_id}       STRING   reverse map

# Registry — fleets
coop:fleet:{id}                                  HASH     id, name, status, revision, timestamps
coop:fleet:{id}:member_ids                       SET      agent ids (active or suspended)
coop:fleet:{id}:member:{agent}                   HASH     tenant, kind, status, timestamps
coop:index:fleets                                SET
coop:index:agent_fleets:{agent}                  SET      reverse lookup

# Registry — agents
coop:agent:{id}                                  HASH     id, kind, base_url, auth_style, health_path, default_tenant_id, priority, required, enabled, mcp_*
coop:agent:{id}:skills                           SET      skill ids (no global skill index)
coop:agent:{id}:routes                           HASH     skill → route JSON
coop:agent:{id}:secret                           STRING   encrypted (COOP_SECRETS_KEK)
coop:index:agents                                SET
coop:agent:{id}:overlays                         SET      overlay skill ids bound to this agent

# Graphs / overlays
coop:graph:{id}                                  STRING   graph definition JSON
coop:index:graphs                                SET      graph ids
coop:overlay:{agent_id}:{skill}                  STRING   overlay binding JSON
coop:index:overlays                              SET      overlay Redis keys (`coop:overlay:{agent}:{skill}`)

# Hub artifacts
coop:result:{task_id}                            HASH     task_id, fleet_id, skill, target_agent, principal_id, agent_id, status, assurance, *_revision, artifact_json, hops_json, created_at
coop:result:index:by_agent:{agent_id}            ZSET     score=ts → task_id
coop:result:index:by_fleet:{fleet_id}            ZSET     score=ts → task_id
coop:run:{workflow_id}                           HASH     workflow_id, fleet_id, status, initiated_by_*, authorization_revision, updated_at
coop:run:{workflow_id}:artifacts                 HASH     stage → task_id or summary JSON
coop:run:index:by_fleet:{fleet_id}               ZSET     score=ts → workflow_id

# Audit & meta
coop:audit:events                                STREAM   event_id, ts, request_id, actor_id, action, fleet_id?, target_agent_id?, prev_rev?, new_rev?, identity_revision?, denial_reason?, payload_json?
coop:meta:seeded                                 STRING   "1" after demo Identity seed
coop:meta:schema                                 STRING   "2"
```

**Do not store:** Lindle contracts/Neo4j SoT, JWT access tokens, assurance as authority, raw Bearer/MCP secrets in results.  
**Legacy keys (removed/migrated):** `coop:fleet:{id}:members`, `coop:audit:log`, `coop:index:skill:*`, agent `skills_json`, sole reliance on `fleet_ids_json`.

### Hot path & atomic rules

- **AuthN:** Bearer → SHA-256 → credential HASH → principal HASH + `SMEMBERS fleet_grants` → assurance from proof method only.
- **Fleet AuthZ:** `sync_fleets` reads edges from Redis; cache keyed by `(fleet_id, revision)`.
- **Atomic writes:** Fleet/member mutations check `If-Match`, bump `revision`, update edge + reverse index, and `XADD coop:audit:events` in the same pipeline/Lua. Principal/credential mutations bump `identity_revision` + `XADD`.
- **Results/runs:** Hub writes `coop:result:*` after `/a2a` (optional TTL via `COOP_RESULT_TTL_SECS`); gateway writes `coop:run:*` on run start. `GET /results/{task_id}` requires `task:read` and allows the storing principal, the mapped agent, a fleet grant, or active membership of the stored fleet. `GET /runs/{workflow_id}` requires `fleet_run:read` and a grant or active membership of the run's fleet. Inactive fleets do not authorize. Missing Redis, or a failed fleet sync, returns 503.
- **Bootstrap order:** `StoreConfig::from_env` → Redis connect → `migrate_to_schema_2` → `seed_if_empty` (Identity demo principals only) → migrate agent `skills_json` → load `IdentityAuth`, agents, and fleets.

---

## 4. Redis Iris Evaluation (not integrated)

[Redis Iris](https://redis.io/iris/) is Redis's agent context engine — distinct from Coop's `coop-store`. Keep auth, agents, fleets, and secrets on plain Redis.

| Capability | Fit | Notes |
|------------|-----|-------|
| **Agent Memory** | High | Alternative/complement to `coop:result:*` for cross-session run context (no secrets) |
| **Lens** | High | Turn/context audit trails; compare with Langfuse before dual-writing |
| **Agent Mesh** | Medium | Only if adding long-lived streaming sessions |
| **Context Gateway** | Medium | Useful only for a conversational single-MCP façade |
| **Intent Router** | Low / avoid | Must **not** bypass deterministic Coop RBAC/`target_agent` routing |
| **Agent Playbooks** | Low–medium | TTL'd read-only digests only; never contracts/negotiations |

Adopted direction: **Option A (`coop-store` keys)** implemented now; Iris remains optional later for Memory/Lens.
