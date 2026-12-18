# Redis hub store (Identity + Registry persistence)

**Crate:** `coop-store` · **BC:** Identity + Registry — [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md)

This is Coop’s **Redis-backed hub store** (auth, agents, fleets). It is **not** a product named “Iris,” and it is **not** [Redis Iris](https://redis.io/iris/). Optional Redis module ideas: [REDIS_IRIS.md](./REDIS_IRIS.md). Result persistence: [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md).

**Target layout (full hub redesign):** [PLAN_REDIS.md](./PLAN_REDIS.md) — Identity, fleets edges, agents, results/runs, audit, indexes (`schema=2`). Companions [PLAN_FLEETS.md](./PLAN_FLEETS.md) · [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md). Below is the **as-built** overview until migration completes.

**Prod:** set `COOP_REQUIRE_REDIS=1` (deploy.yml / compose / Cloud Run when Redis URL is configured).

**Layers (SOLID / single responsibility):**

| Module | Responsibility |
|--------|----------------|
| `config` | Load env (`COOP_REDIS_URL`, `COOP_SECRETS_KEK`, `COOP_REQUIRE_REDIS`) |
| `connectivity` | Redis infra — connect + PING |
| `auth` | Identity port — principals + credentials under `coop:auth:*` |
| `agents` / `fleets` | Registry port — adapter registry / fleet roster |
| `bootstrap` | Wire store + `registry: RegistryConfig`; no Redis commands of its own |

**Not stored (yet):** Temporal workflow artifacts, A2A/`message/send` answers (MCP / AgentsHttp / MAS / peers) — see [TODO_RESULT_STORE.md](./TODO_RESULT_STORE.md).  
Also not stored: Lindle contracts/RFQs as SoT, JWT access tokens.

---

## Env (3 Redis-related vars)

```bash
# Local Docker Redis
docker compose up -d redis
export COOP_REDIS_URL=redis://127.0.0.1:6379/0
export COOP_SECRETS_KEK=local-dev-kek-change-me
# optional hard-require Redis (no in-memory demo):
# export COOP_REQUIRE_REDIS=1

# Redis Cloud (TLS)
# export COOP_REDIS_URL='rediss://default:PASSWORD@redis-….cloud.redislabs.com:PORT'
# export COOP_SECRETS_KEK='…'
# export COOP_REQUIRE_REDIS=1
```

`REDIS_URL` is accepted as an alias of `COOP_REDIS_URL`.

---

## Auth key layout (linked)

```text
coop:auth:principal:{agent_id}                HASH   identity card
coop:auth:principal:{agent_id}:credentials    SET    refs → api:{hash} | mtls:{subject}
coop:auth:credential:api:{sha256(key)}        HASH   agent_id, kind, label, status, …
coop:auth:credential:mtls:{subject}           HASH   agent_id, kind, status
coop:auth:index:principals                    SET
```

**How they connect**

- Credential → principal: field `agent_id` on the credential HASH (AuthN hot path).
- Principal → credentials: SET `…:credentials` lists `api:{hash}` / `mtls:{subject}` (inventory / revoke).

```text
Bearer agent-a-demo-key
  → SHA-256
  → HGETALL coop:auth:credential:api:{hash}   # agent_id=agent-a
  → HGETALL coop:auth:principal:agent-a       # roles, tenant
```

Reverse:

```text
SMEMBERS coop:auth:principal:agent-a:credentials
  → api:abc…  mtls:CN=…
```

---

## Agents / fleets

```text
coop:agent:{id} (+ :skills SET, :routes, :secret)   # skills under agent — not coop:index:skill:*
coop:fleet:{id} (+ :members)                        # as-built; target → member_ids + member:{agent} — PLAN_REDIS
coop:index:agents / coop:index:fleets
coop:meta:seeded
```

---

## Bootstrap flow

1. `StoreConfig::from_env()`
2. `RedisConn::connect(url)` if URL set
3. `AuthStore` / `AgentStore` / `FleetStore` via `CoopStore` facade
4. `seed_if_empty` once — **Identity principals only** (no agent/fleet env seed)
5. `IdentityAuth` built from **`AuthStore` only** (not mixed into connectivity)
6. Agents/fleets loaded from Redis; register more via Identity-gated `POST /agents/connect`
