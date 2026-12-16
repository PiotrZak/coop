# Fleet research brief — how it works now

**Purpose:** as-built map for a fleet rewrite. Read this first; treat [FLEET.md](./FLEET.md) as the short product intent.  
**Implementation plan:** [PLAN_FLEETS.md](./PLAN_FLEETS.md)  
**Related:** [BOUNDED_CONTEXTS](./BOUNDED_CONTEXTS.md) · [STORE](./STORE.md) · [PROCESS](./PROCESS.md) · [TODO_ARCHITECTURE](./TODO_ARCHITECTURE.md) · [ENV](./ENV.md)

**Status of this doc:** observation of current code on `main` / recent hub branches — not a committed redesign.

---

## 1. What a Fleet is (intent)

A **Fleet** is a named roster for one **company / pilot** trust boundary.

| Is | Is not |
|----|--------|
| Named set of **agent ids** (systems: Lindle, MAS, MCP, peers, demo sequencer, gate actor ids) | Per-backend fleet (`agents-http` fleet vs `mas` fleet) |
| Membership ACL for hub dispatch + Temporal gates | Deal / counterparty model (that stays in Lindle) |
| Built by Identity-gated `POST /agents/connect` + optional `fleet_id` | Env-seeded product config (`COOP_FLEETS_JSON` ignored) |

Intended composition (from [FLEET.md](./FLEET.md)):

```text
Fleet "procurement" / "ProcureIQ"
  agents-http              Lindle (primary)
  mas                      optional
  mcp                      optional
  procurement-orchestrator optional demo sequencer
  agent-a / agent-b        demo gate / peer ids when present
```

---

## 2. Dual model (important)

There are **two** Fleet shapes today. Process does **not** import `coop_domain::Fleet`.

### 2.1 Hub / Registry — `coop_domain::Fleet`

**File:** [`crates/coop-domain/src/fleet.rs`](../crates/coop-domain/src/fleet.rs)

```text
Fleet {
  id: String,
  agents: [ FleetAgent { id, tenant, role: system } ]
}
```

- `FleetRole` is systems-only; JSON `"agent"` still deserializes as `system`.
- Helpers: `contains`, `get`, `ensure_system`, `ensure_system_in`, `members` / `speakers` / `systems` (aliases).
- Member `tenant` is a **roster label**, not Lindle deal isolation (`principal.tenant_id` / Lindle `tenantId` are separate — see TODO_ARCHITECTURE).

### 2.2 Process — `coop_temporal::domain::Fleet`

**File:** [`crates/coop-temporal/src/domain.rs`](../crates/coop-temporal/src/domain.rs)

```text
Fleet {
  id: String,
  members: [String],   // all agent ids
  systems: [String],   // role system|agent from JSON
}
```

- Built by `Fleet::from_json` from hub `GET /fleets/{id}` body.
- Gate ACL: `allows_member(actor)` → id ∈ `members`.
- Rejects empty members / empty systems at parse time.

**Implication for rewrite:** any new hub JSON shape must keep Temporal’s projection working, or Process must be updated in the same change.

---

## 3. Persistence (Redis)

**File:** [`crates/coop-store/src/fleets.rs`](../crates/coop-store/src/fleets.rs) · keys in [`keys.rs`](../crates/coop-store/src/keys.rs)

| Key | Type | Content |
|-----|------|---------|
| `coop:fleet:{id}` | HASH | `id`, `created_at` |
| `coop:fleet:{id}:members` | HASH | field = agent id → JSON `{ tenant, role: "system" }` |
| `coop:index:fleets` | SET | fleet ids |

`put_fleet` **replaces** the members hash (delete + rewrite). Role always written as `"system"`.

**Boot:** [`bootstrap.rs`](../crates/coop-store/src/bootstrap.rs) loads `store.fleets().list_fleets()` into `RegistryConfig.fleets` when Redis is up. No Redis → empty fleets + in-memory demo auth.

**Not stored:** Temporal run state, hop results, counterparties.

---

## 4. HTTP surface

### 4.1 Registry (intended product)

| Method | Path | Behavior |
|--------|------|----------|
| `GET` | `/fleets` | Prefer Redis `list_fleets`; on error/warn fall back to in-memory `AppState.fleets` |
| `GET` | `/fleets/{id}` | Prefer Redis `get_fleet`; else memory; 404 if missing |
| `POST` | `/agents/connect` | Optional `fleet_id` — see §5 |

Handlers: [`crates/coop-a2a/src/http/registry.rs`](../crates/coop-a2a/src/http/registry.rs).  
Auth for list/get: **none** today (open read). Connect: Identity `agent.register` + Trust ≥ High.

### 4.2 Process control on gateway (tension)

**File:** [`crates/coop-a2a/src/temporal_fleet.rs`](../crates/coop-a2a/src/temporal_fleet.rs)

| Method | Path | Role |
|--------|------|------|
| `POST` | `/fleets/{id}/runs` | Start PrePilot / Onboarding / ContractPipeline |
| `POST` | `/fleets/{id}/runs/{workflow_id}/signal` | Gate / AnswerBatch |
| `GET` | `/fleets/{id}/runs/{workflow_id}` | Describe workflow |

`fleet_id` is passed into workflow **input**; signal/status mostly ignore path `fleet_id` after auth.

**Doc conflict:** [PROCESS.md](./PROCESS.md) says the gateway must **not** host `/fleets/{id}/runs*` and must not depend on the Temporal SDK. Current gateway **does** both (`temporalio-client` in `coop-a2a`). Rewrite research should decide: move runs back to CLI/worker-only, or update PROCESS.md as the new product surface.

---

## 5. Connect → roster update

**Files:** [`connect.rs`](../crates/coop-a2a/src/connect.rs) · [`http/registry.rs`](../crates/coop-a2a/src/http/registry.rs)

Flow:

```text
POST /agents/connect { kind, base_url, auth_secret, fleet_id? }
  → Identity: agent.register (High trust)
  → prepare(): build adapter + ensure_ready()
  → if store: put_agent + put_mcp_scope + ensure_system_in(redis fleets) + put_fleet
  → commit(): registry.upsert + ensure_system_in(memory fleets) + MCP card ads
```

- `fleet_id` omitted → agent registered, **not** added to any fleet.
- Memory and Redis are updated in the same request when store is configured.
- Restart: Redis fleets reload at boot; memory is rehydrated from Redis list.

Example:

```bash
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"agents_http","base_url":"…","auth_secret":"…","fleet_id":"procurement"}'
```

---

## 6. Routing AuthZ (membership)

**File:** [`crates/coop-a2a/src/hub.rs`](../crates/coop-a2a/src/hub.rs) — `ensure_fleet_membership`

On `/a2a` `message/send`, after skill AuthZ:

1. Resolve target agent for skill.
2. **Membership:** caller and target must both `contains` on **some** shared fleet.
3. **Bypass:** `Role::Service` or `Role::Admin` (Temporal worker / ops keys).
4. **Open mode:** if in-memory fleet list is **empty**, membership is skipped (local demos).

```text
Principal ──AuthN/skill──► Hub ──membership──► AgentBackend.dispatch
```

**Gap:** membership always reads **`HubService`’s in-memory `fleets`**, not Redis live. `GET /fleets` can show Redis while AuthZ uses memory. They stay in sync on connect + boot, but not if Redis is edited out-of-band or another replica updates store.

Principals like `agent-a` only pass membership if they were **added as fleet members** (connect/peer seed or manual roster). Demo keys alone do not put them on a fleet.

---

## 7. Process / Temporal usage

```text
Worker activity load_fleet(fleet_id)
  → GET {COOP_BASE_URL}/fleets/{id}  (Bearer COOP_API_KEY = Service)
  → coop_temporal::Fleet::from_json
  → workflow state; gates call allows_member(actor)
```

**Adapter:** [`crates/coop-temporal/src/adapters.rs`](../crates/coop-temporal/src/adapters.rs) `CoopHttpAdapter::load_fleet`  
**Activity:** [`activities.rs`](../crates/coop-temporal/src/activities.rs)  
**Workflows using fleet:** ContractPipeline, PrePilotAnalysis, TenantOnboarding (`fleet_id` on input + workflow id prefix `proc:{fleet_id}:…`).

Gate actors (`agent-a`, etc.) must be **members** of the hub fleet JSON or Temporal rejects the signal path that checks `allows_member`.

---

## 8. Config / seed

| Knob | Today |
|------|--------|
| `COOP_FLEETS_JSON` | **Ignored** (warn) — not a product API |
| Connect `fleet_id` | **Canonical** way to build rosters |
| `demo_procurement_fleet()` | Tests only — [`coop-registry/src/backends/fleets.rs`](../crates/coop-registry/src/backends/fleets.rs) |
| Empty Redis | Seeds demo **Identity** principals only — not fleets/agents |

---

## 9. As-built sequence (happy path)

```mermaid
sequenceDiagram
  participant Op as Operator / CI
  participant GW as coop-gateway
  participant Redis as Redis
  participant TW as temporal-worker
  participant T as Temporal

  Op->>GW: POST /agents/connect fleet_id=procurement
  GW->>Redis: put_agent + put_fleet members
  GW->>GW: memory fleets ensure_system

  Op->>GW: POST /fleets/procurement/runs (or CLI start)
  GW->>T: start workflow(fleet_id=…)
  T->>TW: poll
  TW->>GW: GET /fleets/procurement
  GW->>Redis: get_fleet
  GW-->>TW: agents[] JSON
  TW->>TW: Fleet::from_json + allows_member on gates

  Op->>GW: POST /a2a message/send (Operator key)
  GW->>GW: skill AuthZ + co-membership vs memory fleets
  GW->>GW: dispatch adapter
```

---

## 10. Known tensions / gaps (rewrite fuel)

Use these as research prompts — not decided work.

| # | Observation | Why it matters |
|---|-------------|----------------|
| 1 | **Two Fleet types** (domain vs temporal projection) | Schema change needs dual update or shared DTO |
| 2 | **AuthZ memory vs GET Redis** | Multi-instance / external Redis edits can diverge |
| 3 | **PROCESS.md vs `temporal_fleet` in gateway** | BC border for “who owns start/signal” is unclear |
| 4 | **No fleet CRUD** beyond connect append | No remove-member, rename, delete, or explicit create API |
| 5 | **Open membership when fleets empty** | Convenient for demos; risky if Redis empty in prod |
| 6 | **Gate actors vs systems** | Docs say systems-only, but demos still need `agent-a` as members; role field is decorative |
| 7 | **Member `tenant` unused by AuthZ** | Label only; multi-tenant fleets not modeled |
| 8 | **List/get fleets unauthenticated** | OK for local; prod may want Identity |
| 9 | **Connect does not mint fleet-scoped keys** | TODO: optional API key mint on connect |
| 10 | **One fleet per company is convention only** | Code allows many fleets; no enforcement of “one pilot → one fleet” |
| 11 | **Demo fleet id drift** | `scripts/up.sh` connects `fleet_id=procurement`; `scripts/demo-draft.sh` defaults `FLEET_ID=ProcureIQ`; test helper uses `"ProcureIQ"` |
| 12 | **Run routes: AuthN only** | `/fleets/{id}/runs*` authenticate but do **not** check fleet membership; signal/status discard path `fleet_id` |
| 13 | **README connect curl uses Operator key** | README shows `agent-a-demo-key` for connect; product docs / `up.sh` require `gateway-service-key` (High trust) |
| 14 | **Stale sibling docs** | `TODO_PROCUREMENT.md` still mentions agent-vs-system roles + `COOP_FLEETS_JSON`; README backlog still lists collapsed fleet items as open |

---

## 11. Research questions (for you)

Fill these before coding a rewrite.

1. **Job of Fleet** — Only AuthZ roster? Also billing / tenant packaging / Temporal run namespace? Something else?
2. **Who may be a member** — Strict systems (adapters only)? Or principals/gate actors too? If both, do we revive roles or use separate lists?
3. **Source of truth** — Redis only with gateway as façade? Replicas reload how often?
4. **API** — Keep connect-as-append? Add `PUT/PATCH /fleets/{id}`? Soft-delete members?
5. **Process border** — Keep `/fleets/{id}/runs*` on gateway, or move fully to Temporal CLI / separate process service?
6. **Projection** — Single shared JSON schema for hub + Temporal, or keep Process as HTTP consumer of a versioned card?
7. **Empty / missing fleet** — Fail closed in prod (`COOP_REQUIRE_REDIS` + non-empty roster)?
8. **Identity link** — Should fleet membership derive from principal roles/tenants instead of manual agent-id lists?
9. **Naming** — Keep “fleet”, or rename (roster / workspace / pilot / tenant-group)?

---

## 12. Code index (quick)

| Concern | Path |
|---------|------|
| Domain model | `crates/coop-domain/src/fleet.rs` |
| Redis store | `crates/coop-store/src/fleets.rs`, `keys.rs` |
| Connect commit | `crates/coop-a2a/src/connect.rs` |
| HTTP list/get/connect | `crates/coop-a2a/src/http/registry.rs` |
| Membership AuthZ | `crates/coop-a2a/src/hub.rs` |
| Temporal runs on gateway | `crates/coop-a2a/src/temporal_fleet.rs` |
| Temporal Fleet + ACL | `crates/coop-temporal/src/domain.rs` |
| load_fleet HTTP | `crates/coop-temporal/src/adapters.rs` |
| Product short doc | `docs/FLEET.md` |
| BC ownership | `docs/BOUNDED_CONTEXTS.md` (Registry owns roster) |

---

## 13. Next

Target design and workstreams: [PLAN_FLEETS.md](./PLAN_FLEETS.md).
