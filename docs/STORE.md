# Redis hub store (Identity + Registry + Hub artifacts)

**Crate:** `coop-store` · **BC:** Identity + Registry + Hub projections — [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md)

This is Coop’s **Redis-backed hub store** (auth, agents, fleets, results, runs, audit). It is **not** a product named “Iris,” and it is **not** [Redis Iris](https://redis.io/iris/). Optional Redis module ideas: [REDIS_IRIS.md](./REDIS_IRIS.md). Design target: [PLAN_REDIS.md](./PLAN_REDIS.md) (`schema=2`).

**Prod:** set `COOP_REQUIRE_REDIS=1` (deploy.yml / compose / Cloud Run when Redis URL is configured).

**Layers (SOLID / single responsibility):**

| Module | Responsibility |
|--------|----------------|
| `config` | Load env (`COOP_REDIS_URL`, `COOP_SECRETS_KEK`, `COOP_REQUIRE_REDIS`, `COOP_RESULT_TTL_SECS`) |
| `connectivity` | Redis infra — connect + PING |
| `auth` | Identity — principals, credentials, `fleet_grants` SET, `identity_revision` |
| `agents` / `fleets` | Registry — adapters; fleet edges + reverse index |
| `results` / `runs` | Hub hop answers + Temporal run metadata |
| `audit` | STREAM `coop:audit:events` |
| `migrate` | schema 1→2 backfill on bootstrap |
| `bootstrap` | Wire store + `registry: RegistryConfig` |

**Not stored:** Lindle contracts/RFQs as SoT, JWT access tokens, raw Bearer / MCP secrets in result payloads.

---

## Env

```bash
docker compose up -d redis
export COOP_REDIS_URL=redis://127.0.0.1:6379/0
export COOP_SECRETS_KEK=local-dev-kek-change-me
# optional:
# export COOP_REQUIRE_REDIS=1
# export COOP_RESULT_TTL_SECS=2592000   # 30d on coop:result:*
```

`REDIS_URL` is accepted as an alias of `COOP_REDIS_URL`.

---

## Key layout (`schema=2`)

```text
# Identity
coop:auth:principal:{id}                         HASH   + identity_revision
coop:auth:principal:{id}:credentials             SET
coop:auth:principal:{id}:fleet_grants            SET    scoped Service/Admin fleets
coop:auth:credential:api:{sha256}                HASH
coop:auth:credential:mtls:{subject}              HASH
coop:auth:index:principals                       SET

# Registry
coop:agent:{id} (+ :skills SET, :routes, :secret)
coop:fleet:{id}                                  HASH   revision, status, name
coop:fleet:{id}:member_ids                       SET
coop:fleet:{id}:member:{agent}                   HASH   tenant, status, …
coop:index:agents / fleets
coop:index:agent_fleets:{agent}                  SET

# Hub
coop:result:{task_id} (+ indexes by agent/fleet)
coop:run:{workflow_id} (+ :artifacts, index by fleet)
coop:audit:events                                STREAM

# Meta
coop:meta:seeded
coop:meta:schema                                 "2"
```

**AuthN hot path**

```text
Bearer key → SHA-256 → credential HASH → principal HASH + SMEMBERS fleet_grants
```

**Fleet AuthZ** loads edges from Redis (Hub `sync_fleets`); membership = active edge or scoped `fleet_grants`. Fail closed when Redis is required and down.

**Legacy (migrated away):** `coop:fleet:{id}:members`, `coop:index:skill:*`, `coop:audit:log`, sole reliance on `fleet_ids_json`.

---

## Bootstrap flow

1. `StoreConfig::from_env()`
2. `RedisConn::connect(url)` if URL set
3. `migrate_to_schema_2` (fleet edges, fleet_grants, drop skill index, set schema)
4. `seed_if_empty` — Identity principals only
5. Agent skills migrate (`skills_json` → `:skills` SET)
6. `IdentityAuth` from `AuthStore`; agents/fleets loaded; register more via `POST /agents/connect`

Writers: hub persists `coop:result:*` after `/a2a` `message/send`; gateway persists `coop:run:*` on `POST /fleets/{id}/runs`.

**Read HTTP**

| Method | Path | AuthZ |
|--------|------|-------|
| `GET` | `/results/{task_id}` | `task:read`; owner principal/agent, or fleet membership / scoped grant |
| `GET` | `/runs/{workflow_id}` | `fleet:run.read`; fleet membership / scoped grant |

`task_id` is the JSON-RPC id stored by the hub after dispatch.
