# Environment variables

**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)

## Upstreams (env seed **or** runtime connect)

Gateway boots with the in-hub sequencer alone. Wire Lindle/MAS/peers via env **or** `POST /agents/connect` after start (no deploy-time URL lock-in). Demo API keys are built-in.

```bash
# After gateway is up (operator key) — Lindle Agents:
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer agent-a-demo-key" \
  -H "Content-Type: application/json" \
  -d '{"base_url":"https://agents.example","auth_secret":"…","fleet_id":"procurement"}'

# MCP bound to an agent + fleet — also written to Agent Card capabilities.extensions:
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer agent-a-demo-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"mcp","base_url":"https://mcp.example/mcp","auth_secret":"…","fleet_id":"procurement","for_agent":"agents-http"}'
```

### Lindle (contract / insights) — optional env seed

| Variable | Required together | Purpose |
|----------|-------------------|---------|
| `AGENTS_SERVICE_URL` | with secret | Lindle Agents → adapter `agents-http` |
| `AGENTS_INTERNAL_SECRET` | with URL | Bearer + `X-Lindle-Agents-Secret` |

### MAS (vote / negotiate assist)

| Variable | Required together | Purpose |
|----------|-------------------|---------|
| `MAS_BASE_URL` | with secret | MAS FastAPI → adapter `mas` |
| `MAS_SECRET` | with URL | Bearer |

### Minimum examples

```bash
# Lindle only
export AGENTS_SERVICE_URL=http://127.0.0.1:8080
export AGENTS_INTERNAL_SECRET=dev-secret

# Lindle + MAS (capability journey + contract pipeline demos)
export AGENTS_SERVICE_URL=http://127.0.0.1:8080
export AGENTS_INTERNAL_SECRET=dev-secret
export MAS_BASE_URL=http://127.0.0.1:8000
export MAS_SECRET=mas-local
```

Then: `cargo run -p coop-a2a --bin coop-gateway`

Auth: `Authorization: Bearer agent-a-demo-key` (or `agent-b-demo-key`).

---

## Optional

| Variable | Default | Purpose |
|----------|---------|---------|
| `COOP_REDIS_URL` or `REDIS_URL` | unset | Redis URL — local Docker `redis://127.0.0.1:6379/0` or Cloud `rediss://…` |
| `COOP_SECRETS_KEK` | unset | App AES key for outbound agent secrets in Redis (required to seed when secrets present) |
| `COOP_REQUIRE_REDIS` | off | `1` in production — refuse in-memory demo fallback |
| `COOP_PROCUREMENT_ORCHESTRATOR` | **on** | In-hub `procurement.sequence` |
| `COOP_FLEETS_JSON` | demo fleet `procurement` if sequencer on | Fleet roster (seed source when Iris empty) |
| `COOP_PEERS_JSON` | none | Extra A2A peers |
| `COOP_MCP_URL` + `MCP_SERVER_SECRET` | none | MCP adapter |
| `COOP_OIDC_*` / `COOP_MTLS_PROXY_HEADERS` | off | JWT / mTLS AuthN |
| `EXA_MCP_URL` + `EXA_API_KEY` | none | **Planned** — Exa system backend ([PLAN_EXA.md](./PLAN_EXA.md)); not wired yet |

Skill→route maps are **fixed in code** (see `backends/lindle.rs`, `backends/mas.rs`) and persisted to Iris on seed. Journey recipes: `journey.rs`.

### Redis

See **[STORE.md](./STORE.md)**. Only three Redis-related vars: URL, KEK, require flag.

```bash
docker compose up -d redis
export COOP_REDIS_URL=redis://127.0.0.1:6379/0
export COOP_SECRETS_KEK=local-dev-kek
```

When URL is set, Coop connects, seeds once if empty (auth under `coop:auth:*`, agents, fleets), then uses Redis as source of truth. Set `COOP_REQUIRE_REDIS=1` in production. Unset URL → in-memory demo (dev/tests only).

---

## Not required

| Concern | How it works |
|---------|----------------|
| Demo principals | Built-in keys; hashed into Iris on first seed |
| Demo fleet | Auto `procurement` when sequencer enabled; written to Iris on seed |
| Sequencer | On unless `COOP_PROCUREMENT_ORCHESTRATOR=0` |
