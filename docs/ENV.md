# Environment variables

**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)

## Necessary (pick a stack)

Gateway needs **at least one upstream** (sequencer alone is not enough). Demo API keys are built-in.

### Lindle (contract / insights)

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
| `COOP_REDIS_URL` or `REDIS_URL` | unset | Redis Cloud TLS URL (`rediss://…`) — durable auth + agents + fleets |
| `COOP_REDIS_HOST` + `COOP_REDIS_PASSWORD` | unset | Alternative to URL (builds `rediss://`; user default `default`) |
| `COOP_REDIS_PORT` / `COOP_REDIS_USERNAME` / `COOP_REDIS_TLS` / `COOP_REDIS_DB` | 6379 / `default` / on / 0 | Pieces when not using full URL |
| `COOP_SECRETS_KEK` | unset | App AES key for outbound agent secrets in Redis (required to seed when secrets present) |
| `COOP_REQUIRE_REDIS` | off | `1` in production — refuse in-memory demo fallback |
| `COOP_PROCUREMENT_ORCHESTRATOR` | **on** | In-hub `procurement.sequence` |
| `COOP_FLEETS_JSON` | demo fleet `procurement` if sequencer on | Fleet roster (seed source when Iris empty) |
| `COOP_PEERS_JSON` | none | Extra A2A peers |
| `COOP_MCP_URL` + `MCP_SERVER_SECRET` | none | MCP adapter |
| `COOP_OIDC_*` / `COOP_MTLS_PROXY_HEADERS` | off | JWT / mTLS AuthN |
| `EXA_MCP_URL` + `EXA_API_KEY` | none | **Planned** — Exa system backend ([PLAN_EXA.md](./PLAN_EXA.md)); not wired yet |

Skill→route maps are **fixed in code** (see `backends/lindle.rs`, `backends/mas.rs`) and persisted to Iris on seed. Journey recipes: `journey.rs`.

### Redis Cloud

See **[STORE.md](./STORE.md)** for a beginner walkthrough.

When Redis is configured (`rediss://` URL or host+password), Coop **PINGs**, seeds once if empty (demo API-key hashes, mTLS bindings, env agents/fleets), then uses Redis Cloud as source of truth. Set `COOP_REQUIRE_REDIS=1` in production. Temporal / Lindle deal data stay out of this Redis.

Unset Redis and leave `COOP_REQUIRE_REDIS` off → in-memory demo (dev/tests only — not durable).

---

## Not required

| Concern | How it works |
|---------|----------------|
| Demo principals | Built-in keys; hashed into Iris on first seed |
| Demo fleet | Auto `procurement` when sequencer enabled; written to Iris on seed |
| Sequencer | On unless `COOP_PROCUREMENT_ORCHESTRATOR=0` |
