# Environment variables

**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md) · [FLEET.md](./FLEET.md)

## Connect-first (Identity → Registry)

Gateway boots with **empty** backends (optional in-hub sequencer only). Register Lindle then MAS via Identity-gated `POST /agents/connect`.

**Connect AuthZ:** skill `agent.register` → scope `agent:register` (Service/Admin permission).  
Use `gateway-service-key` (Service, scoped to `procurement`) or Admin — **not** Operator (`operator-demo-key`).  
Assurance is proof-only (SharedSecret→Low); step-up to High for admin ops is P2 ([PLAN_AUTH_TRUST](./PLAN_AUTH_TRUST.md)).

```bash
# 1) Lindle first
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"agents_http","base_url":"https://agents.example","auth_secret":"…","fleet_id":"procurement"}'

# 2) MAS second
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"mas","base_url":"https://mas.example","auth_secret":"…","fleet_id":"procurement"}'

# 3) Lindle MCP — tenant graph (source for capability.journey 0.pull.*)
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"mcp","id":"mcp-lindle","base_url":"'"$LINDLE_API"'/mcp","auth_secret":"'"$MCP_SERVER_SECRET"'","fleet_id":"procurement","skills":["list-all-suppliers","renewal-impact-analysis","top-risk-suppliers"]}'

# 4) Pipeworx Open Contracting — OCDS sink (0.push.ocds); anonymous OK
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"mcp","id":"pipeworx","base_url":"https://gateway.pipeworx.io/open-contracting/mcp","auth_secret":"","fleet_id":"procurement","skills":["oc_coverage","oc_tender_search","oc_recent","oc_process_history"]}'

# 5) Exa MCP — web search / fetch. Keyless OK; optional EXA_API_KEY as Bearer.
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"mcp","id":"exa","base_url":"https://mcp.exa.ai/mcp","auth_secret":"'"${EXA_API_KEY:-}"'","auth_style":"bearer","fleet_id":"procurement","skills":["web_search_exa","web_fetch_exa"]}'
```

Kinds: `agents_http` · `mas` · `mcp` · `a2a_peer` / `peer`.  
MCP `auth_secret` may be empty (anonymous hosts, including Exa keyless search/fetch). MCP `skills` are required and persisted to Redis.

Auth for `/a2a` hops: `Authorization: Bearer gateway-service-key` (Service, fleet-scoped) or `operator-demo-key` (Operator — needs fleet membership or open fleets). Permission gates skills; co-membership / fleet scope gates fleet.

---

## Store / Identity

| Variable | Default | Purpose |
|----------|---------|---------|
| `COOP_REDIS_URL` or `REDIS_URL` | unset | Redis — local `redis://127.0.0.1:6379/0` or Cloud `rediss://…` |
| `COOP_RESULT_TTL_SECS` | unset | Optional TTL (seconds) on `coop:result:*` hashes |
| `COOP_SECRETS_KEK` | unset | Encrypt outbound agent secrets in Redis (needed when connecting agents with secrets) |
| `COOP_REQUIRE_REDIS` | off | `1` in production — refuse in-memory demo fallback |
| `COOP_OIDC_*` / `COOP_MTLS_PROXY_HEADERS` | off | JWT / mTLS AuthN (raises **assurance**, not permissions) |
| `COOP_DEV_ASSURANCE_RELAX` | off | `1` local only — SharedSecret Service/Admin may satisfy High mins (connect) |
| `COOP_DEV_OPEN_FLEETS` | off | `1` local only — allow A2A when no fleets loaded (otherwise fail closed) |
| `COOP_ALLOW_IMPLICIT_FLEET_CREATE` | on | `0` require `POST /fleets` before connect-join; default allows deprecated create-on-connect |
| `COOP_ALLOW_DIRECT_TEMPORAL` | off | `1` break-glass only — allow `coop-temporal-start` / `coop-temporal-signal` CLIs (otherwise use Hub) |
| `PIPEWORX_API_KEY` | unset | Optional Bearer for Open Contracting MCP (`anonymous` if unset) — [PLAN_MCP_PROCUREMENT](./PLAN_MCP_PROCUREMENT.md) |
| `EXA_API_KEY` | unset | Optional Exa API key for `POST /agents/connect` (`auth_style=bearer`). Empty = keyless Exa search/fetch (free tier rate-limits within ~2 calls — use a key for real runs). **Never** connect Exa with the placeholder `anonymous` (Pipeworx tolerates it; Exa answers 401 Invalid API key). Gateway does **not** boot-seed Exa. [PLAN_EXA](./PLAN_EXA.md) |
| `EXA_MCP_URL` | `https://mcp.exa.ai/mcp` | Optional override for the Exa connect `base_url` (docs / live smoke). Not read at gateway boot. |
| `MCP_ENTERPRISE_PROC_URL` / `MCP_ZAVORA_PROC_URL` / `MCP_ZAVORA_SUPPLIER_URL` | unset | Streamable-HTTP bridge bases for `scripts/connect-procurement-mcps.sh` |

Empty Redis seeds **demo Identity principals only** — never agents/fleets from env.

---

## Health probes

| Path | Role | Checks |
|------|------|--------|
| `GET /health` | Liveness | Process up (`{ "ok": true, "role": "auth_hub" }`) — Docker / Cloud Run |
| `GET /ready` | Readiness | Redis · Temporal · agents · **MCP connectors** · BC summary; **503** if any required check fails |

`/ready` dependencies: Redis PING when `COOP_REDIS_URL` is set; Temporal connect via `TEMPORAL_ADDRESS` / `TEMPORAL_NAMESPACE` (+ `TEMPORAL_API_KEY` on prod Cloud); `ensure_ready` on every registered agent (`POST /agents/connect`); `dependencies.connectors` lists MCP backends (`kind=mcp`) with `id` / `base_url` / `skills` / `ok`. Empty agent/connector roster is OK (connect-first).

**Temporal split:** local / compose → `localhost:7233` or `temporal:7233` (no API key). **Prod only** → Temporal Cloud via GitHub `TEMPORAL_*` + Secret Manager `TEMPORAL_API_KEY` ([DEPLOY.md](./DEPLOY.md)).

## Optional (hub)

| Variable | Default | Purpose |
|----------|---------|---------|
| `COOP_PROCUREMENT_ORCHESTRATOR` | **off** | In-hub `procurement.sequence` demo (`1` to enable) |
| `TEMPORAL_ADDRESS` | `localhost:7233` | Local default; prod sets `HANDLE.tmprl.cloud:7233` |
| `TEMPORAL_NAMESPACE` | `default` | Local default; prod sets full Cloud `HANDLE` |
| `TEMPORAL_API_KEY` | none | **Prod Cloud only** — TLS + Bearer |
| `TEMPORAL_TASK_QUEUE` | `procurement` | Worker / fleet start task queue |
| `EXA_MCP_URL` / `EXA_API_KEY` | unset | Connect-time only — register `id=exa` via `POST /agents/connect` ([PLAN_EXA.md](./PLAN_EXA.md)) |

Skill→route maps are **fixed in code** (`agents_http_config`, `mas_config`) and applied on connect. Journey recipes: Process BC `coop-temporal` / `journey.rs`.

### Deprecated env seed (ignored)

If set, Coop logs a warning and **does not** register backends/fleets from them:

`AGENTS_SERVICE_URL` · `AGENTS_INTERNAL_SECRET` · `MAS_BASE_URL` · `MAS_SECRET` · `COOP_MCP_URL` · `MCP_SERVER_SECRET` · `COOP_PEERS_JSON` · `COOP_FLEETS_JSON`

Use `POST /agents/connect` instead.

### Redis

See **[STORE.md](./STORE.md)**.

```bash
docker compose up -d redis
export COOP_REDIS_URL=redis://127.0.0.1:6379/0
export COOP_SECRETS_KEK=local-dev-kek
```

Then: `cargo run -p coop-a2a --bin coop-gateway` → connect Lindle → connect MAS.

---

## Identity admin (provision)

Create principals and mint API keys (Redis required). Admin + High assurance (or `COOP_DEV_ASSURANCE_RELAX=1`). See [PLAN_IDENTITY_PROVISION.md](./PLAN_IDENTITY_PROVISION.md).

```bash
# Create principal (demo admin key)
curl -sS -X POST "$COOP_URL/identity/principals" \
  -H "Authorization: Bearer admin-demo-key" \
  -H "Content-Type: application/json" \
  -d '{"agent_id":"ops-1","tenant_id":"shared","roles":["operator"]}'

# Mint API key (plaintext returned once)
curl -sS -X POST "$COOP_URL/identity/principals/ops-1/credentials/api" \
  -H "Authorization: Bearer admin-demo-key" \
  -H "Content-Type: application/json" \
  -d '{"label":"laptop"}'

# Revoke by key hash from mint response
curl -sS -X POST "$COOP_URL/identity/credentials/api/$HASH/revoke" \
  -H "Authorization: Bearer admin-demo-key"
```

---

## Not required

| Concern | How it works |
|---------|----------------|
| Demo principals | Built-in / seeded into Redis when empty (`admin-demo-key`, …) |
| Fleet roster | Created/updated on connect (`fleet_id`) |
| Sequencer | Off unless `COOP_PROCUREMENT_ORCHESTRATOR=1` |
