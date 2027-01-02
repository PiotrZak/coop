# `coop-store`

Redis persistence adapter for Coop (schema 2). It maps `coop-domain` and `coop-registry` types to Redis and implements `SharedSecretLookup` and `MtlsLookup` for `coop-identity`.

> [!NOTE]
> `coop-store` is an infrastructure adapter, not a domain crate. Domain invariants (`Principal`, `Fleet`, `FleetAgent`, `Role`, trust/RBAC rules) live in `coop-domain`.

## Architecture

```mermaid
flowchart LR
    Callers["coop-a2a / coop-identity"] -->|"bootstrap() / CoopStore\nSharedSecretLookup, MtlsLookup"| Store["CoopStore (store.rs)"]
    Store --> Auth["auth.rs\nPrincipals & credentials"]
    Store --> Agents["agents.rs\nBackends, routes, KEK secrets"]
    Store --> Fleets["fleets.rs\nFleets & member edges"]
    Store --> Records["records.rs\nAudit stream, results, runs"]
    Store --> Graphs["graphs.rs\nGraph defs & overlay bindings"]
    Store --> Boot["bootstrap.rs\nEnv wiring & dev seeding"]
    Auth & Agents & Fleets & Records & Graphs --> Helpers["keys.rs + crypto.rs"]
    Helpers --> Redis[("Redis (schema=2)\ncoop:auth:* · coop:agent:* · coop:fleet:*\ncoop:graph:* · coop:overlay:*\ncoop:result:* · coop:run:* · coop:audit:events")]
```

## Modules

| File | Responsibility |
|---|---|
| `lib.rs` | Public re-exports and `now_millis()` |
| `store.rs` | `StoreConfig`, `RedisConn`, and `CoopStore` handle |
| `bootstrap.rs` | `bootstrap()` / `bootstrap_with()`, startup route reconciliation |
| `auth.rs` | Principals, `fleet_grants`, API key & mTLS credentials (`SharedSecretLookup`, `MtlsLookup`) |
| `agents.rs` | Agent configs, skills, routes, MCP scopes, AES-GCM encrypted secrets (`list_agents` pipelined) |
| `fleets.rs` | Fleet snapshots, per-member edges, reverse `agent → fleets` index (`list_fleets` pipelined) |
| `graphs.rs` | Graph definitions, overlay bindings, compile-on-load catalog |
| `records.rs` | `coop:audit:events` stream, hybrid run folders (`coop:run:{fleet}:{tenant}:{suffix}` + `:steps`), standalone `coop:result:*` Hash + payload keys |
| `crypto.rs` | `COOP_SECRETS_KEK` derivation, secret encryption/decryption, API key generation & SHA-256 hashing |
| `keys.rs` | Canonical Redis key builders (`run_folder()` strips duplicate `proc:{fleet}:` prefixes) |

## Redis Key Layout (Schema 2)

| Domain | Key Pattern | Type | Notes |
|---|---|---|---|
| **Auth** | `coop:auth:principal:{agent_id}` | `HASH` | Principal metadata & `identity_revision` |
| | `coop:auth:principal:{agent_id}:fleet_grants` | `SET` | Scoped fleet grants |
| | `coop:auth:principal:{agent_id}:credentials` | `SET` | Linked `api:{hash}` / `mtls:{subject}` refs |
| | `coop:auth:credential:api:{hash}` | `HASH` | SHA-256 API key → `agent_id` + status |
| | `coop:auth:credential:mtls:{subject}` | `HASH` | mTLS subject → `agent_id` + status |
| | `coop:auth:index:principals` | `SET` | All principal IDs |
| **Agents** | `coop:agent:{id}` | `HASH` | Backend config & MCP scope |
| | `coop:agent:{id}:skills` | `SET` | Skill IDs owned by the agent |
| | `coop:agent:{id}:routes` | `HASH` | `skill → SkillRoute` JSON |
| | `coop:agent:{id}:secret` | `STRING` | Encrypted `auth_secret` (requires `COOP_SECRETS_KEK`) |
| | `coop:index:agents` | `SET` | All agent IDs |
| | `coop:agent:{id}:overlays` | `SET` | Overlay skill ids bound to this agent |
| **Graphs** | `coop:graph:{id}` | `STRING` | Graph definition JSON |
| | `coop:index:graphs` | `SET` | All graph IDs |
| | `coop:overlay:{agent_id}:{skill}` | `STRING` | Overlay binding JSON |
| | `coop:index:overlays` | `SET` | Overlay Redis keys (`coop:overlay:{agent}:{skill}`) |
| **Fleets** | `coop:fleet:{id}` | `HASH` | Fleet status, name, revision |
| | `coop:fleet:{id}:member_ids` | `SET` | Member agent IDs |
| | `coop:fleet:{id}:member:{agent_id}` | `HASH` | Per-member tenant & status |
| | `coop:index:agent_fleets:{agent_id}` | `SET` | Reverse index of fleets per agent |
| | `coop:index:fleets` | `SET` | All fleet IDs |
| **Workflow Runs** | `coop:run:{fleet}:{tenant}:{suffix}` | `HASH` | Run summary (`workflow_id`, `workflow_name`, `fleet_id`, `tenant_id`, `status`, `last_agent`, `last_backend`, `updated_at`, optional TTL) |
| | `coop:run:{fleet}:{tenant}:{suffix}:steps` | `HASH` | Chronological fields `{created_at:013}:{skill}:{task_id}` → full `StoredResult` JSON incl. `backend_kind` & artifact |
| | `coop:run:{workflow_id}` | `STRING` | Lifecycle `StoredRun` snapshot (`GET /runs/{workflow_id}`) |
| **Standalone Results** | `coop:result:{task_id}` | `HASH` | Metadata for `/a2a` calls without `workflow_id` (`status`, `fleet_id`, `tenant_id`, `skill`, `target_agent`, `backend_kind`, `artifact_name`, `mime_type`, optional TTL) |
| | `coop:result:{task_id}:artifact` | `STRING` | Unescaped JSON artifact payload (optional TTL) |
| | `coop:result:{task_id}:hops` | `STRING` | Optional compact hops JSON (optional TTL) |
| **Audit & Meta** | `coop:audit:events` | `STREAM` | `XADD` capped at `MAXLEN ~ 100000` |

## Stored Data & Schemas

- **Principals (`coop:auth:principal:{agent_id}`)**: `agent_id`, `tenant_id`, `roles_json`, `identity_revision`, `status` (`active` / `disabled`), `created_at`, `updated_at`; plus `fleet_grants` (`SET` of `fleet_id`) and `credentials` (`SET` of `api:{hash}` / `mtls:{subject}`).
- **Credentials**:
  - API keys (`coop:auth:credential:api:{hash}`): `agent_id`, `principal_id`, `kind` (`"api"`), `label`, `status` (`active` / `disabled` / `revoked`), `created_at`, `revoked_at` (plaintext keys are never stored; only SHA-256 hashes).
  - mTLS (`coop:auth:credential:mtls:{subject}`): `agent_id`, `kind` (`"mtls"`), `status`.
- **Agents (`coop:agent:{id}`)**: `id`, `kind` (`agents_http` / `mcp` / `a2a_peer` / `mas_http`), `base_url`, `auth_style`, `health_path`, `default_tenant_id`, `priority`, `required`, `enabled`, `mcp_fleet_id`, `mcp_for_agent`; plus `:skills` (`SET`), `:routes` (`skill → SkillRoute` JSON), and `:secret` (AES-GCM encrypted `auth_secret`).
- **Fleets (`coop:fleet:{id}`)**: `id`, `name`, `status` (`active` / `suspended` / `archived`), `revision`, `created_at`, `updated_at`; plus `:member_ids` (`SET`) and `:member:{agent_id}` (`tenant`, `kind`, `status`, `joined_at`, `updated_at`).
- **Results (`coop:result:{task_id}`)**: JSON `StoredResult` (`task_id`, `fleet_id`, `skill`, `target_agent`, `principal_id`, `agent_id`, `status`, `assurance`, `identity_revision`, `fleet_revision`, `artifact_json`, `hops_json`, `created_at`).
- **Runs (`coop:run:{workflow_id}`)**: JSON `StoredRun` (`workflow_id`, `fleet_id`, `status`, `initiated_by_principal`, `initiated_by_agent`, `authorization_revision`, `updated_at`).
- **Audit (`coop:audit:events`)**: `event_id`, `ts`, `actor_id`, `action` (`identity.principal.updated`, `identity.credential.revoked`, `fleet.updated`), and optional `request_id`, `fleet_id`, `target_agent_id`, `prev_rev`, `new_rev`, `identity_revision`, `denial_reason`, `payload_json`.
## Environment & Boot Behavior

| Variable | Effect |
|---|---|
| `COOP_REDIS_URL` / `REDIS_URL` | Required Redis connection URL (`redis://` or `rediss://`). `bootstrap()` fails if unset. |
| `COOP_SECRETS_KEK` | Key-encryption key used to encrypt/decrypt agent `auth_secret` values. |
| `COOP_RESULT_TTL_SECS` | Optional expiration (seconds) applied to `coop:run:*` folder keys and `coop:result:*` keys. |
| `COOP_JWT_ISSUER` / `COOP_JWT_AUDIENCE` / `COOP_JWT_HS256_SECRET` | Optional HS256 JWT AuthN (set all three to enable `OAuth2` / `OpenIdConnect` `Medium` assurance in `bootstrap()`). |

## Testing

```bash
# Unit tests (crypto + keys)
cargo test -p coop-store

# Live Redis integration tests (skipped when COOP_REDIS_URL is unset)
COOP_REDIS_URL=redis://127.0.0.1:6379/0 cargo test -p coop-tests --test redis_plan --test identity_provision
```
