# Redis Cloud store (Iris)

**Crate:** `coop-store`  
**Backend:** [Redis Cloud](https://redis.io/cloud/) (managed Redis) — durable across deploys and machine restarts.  
**Scope:** authentication + agent registry + fleets only.  
**Not stored:** Temporal workflows, Lindle contracts/RFQs, LangGraph checkpoints, JWT access tokens.

---

## What Redis Cloud is (beginner)

Redis is a remote key→value database. **Redis Cloud** hosts it for you (you do not run `redis-server` yourself).

- Coop connects over the internet with **TLS** (`rediss://…`)
- Data stays in Redis Cloud when Cloud Run / your laptop restarts
- You get a **public endpoint**, **username** (usually `default`), and **password** from the Redis Cloud console

Local `redis-server` is fine only for throwaway experiments. Production = Redis Cloud.

---

## Environment

### Recommended (full URL from Redis Cloud)

Copy the **public endpoint** connection string from Redis Cloud → Database → **Connect**. Prefer the TLS form:

```bash
# Production — require Redis (no in-memory demo fallback)
export COOP_REQUIRE_REDIS=1

# TLS URL (note rediss = Redis + TLS). Password may contain special chars; prefer the console’s copy-paste URL.
export COOP_REDIS_URL='rediss://default:YOUR_PASSWORD@redis-XXXXX.cXXXXX.cloud.redislabs.com:XXXXX'

# Encrypts outbound Lindle/MAS secrets inside Redis (pick a long random string; store in a secret manager)
export COOP_SECRETS_KEK='another-long-random-string-not-the-redis-password'
```

### Alternative (pieces)

```bash
export COOP_REQUIRE_REDIS=1
export COOP_REDIS_HOST=redis-XXXXX.cXXXXX.cloud.redislabs.com
export COOP_REDIS_PORT=XXXXX
export COOP_REDIS_USERNAME=default
export COOP_REDIS_PASSWORD='YOUR_PASSWORD'
export COOP_REDIS_TLS=1          # default true when using host pieces
export COOP_REDIS_DB=0
export COOP_SECRETS_KEK='…'
```

| Variable | Required in prod | Purpose |
|----------|------------------|---------|
| `COOP_REDIS_URL` or `REDIS_URL` | one of URL **or** HOST+PASSWORD | Connection (`rediss://` for Cloud) |
| `COOP_REDIS_HOST` + `COOP_REDIS_PASSWORD` | alt to URL | Build `rediss://` URL |
| `COOP_REDIS_USERNAME` | no (default `default`) | Redis Cloud ACL user |
| `COOP_REDIS_PORT` | no (default `6379`) | Cloud often uses a non-6379 port |
| `COOP_REDIS_TLS` | no (default **on** for host mode) | Use `rediss://` |
| `COOP_SECRETS_KEK` | **yes** when seeding agents with secrets | App-level encryption of outbound secrets |
| `COOP_REQUIRE_REDIS` | **yes in production** (`1`) | Refuse to start without Redis |

`REDIS_URL` is accepted as an alias of `COOP_REDIS_URL` (Heroku / many PaaS).

---

## Keys

```text
coop:principal:{agent_id}           HASH
coop:cred:api:{sha256(key)}         HASH   # never plaintext inbound keys
coop:cred:mtls:{subject}            HASH
coop:index:principals               SET

coop:agent:{id}                     HASH
coop:agent:{id}:routes              HASH
coop:agent:{id}:secret              STRING # v1: AES-GCM (COOP_SECRETS_KEK)
coop:index:agents                   SET
coop:index:skill:{skill}            ZSET

coop:fleet:{id}                     HASH
coop:fleet:{id}:members             HASH
coop:index:fleets                   SET

coop:meta:seeded                    STRING
```

---

## Bootstrap

1. Build agent/fleet config from env (Lindle URL, etc.).
2. Connect to Redis Cloud; **PING** must succeed.
3. If empty → seed demo API-key hashes + env agents/fleets once.
4. AuthN lookups and fleet reads use Redis thereafter.

Dev-only: omit Redis URL **and** leave `COOP_REQUIRE_REDIS` unset → in-memory demo (not durable).

---

## Security

- Inbound API keys: SHA-256 only in Redis.
- Outbound adapter secrets: AES-256-GCM via `COOP_SECRETS_KEK` (separate from the Redis password).
- Always `rediss://` to Redis Cloud.
- In Redis Cloud: restrict **source IPs** if possible; use a strong DB password; do not commit URLs/passwords.
