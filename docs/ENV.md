# Environment variables

**Related:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md)

## Necessary (pick a stack)

Gateway needs **at least one upstream**. Demo API keys are built-in (no env).

### Lindle (contract / insights) — typical procurement

| Variable | Required together | Purpose |
|----------|-------------------|---------|
| `AGENTS_SERVICE_URL` | with secret | Lindle Agents base URL → adapter `agents-http` |
| `AGENTS_INTERNAL_SECRET` | with URL | Bearer + `X-Lindle-Agents-Secret` |

### MAS (vote / negotiate assist)

| Variable | Required | Purpose |
|----------|----------|---------|
| `MAS_BASE_URL` | yes to enable | MAS FastAPI → adapter `mas` |
| `MAS_SECRET` | no (default `mas-local`) | Bearer |

### Minimum examples

```bash
# Lindle only
export AGENTS_SERVICE_URL=http://127.0.0.1:8080
export AGENTS_INTERNAL_SECRET=dev-secret

# Lindle + MAS (full Flow 1/2 demos)
export AGENTS_SERVICE_URL=http://127.0.0.1:8080
export AGENTS_INTERNAL_SECRET=dev-secret
export MAS_BASE_URL=http://127.0.0.1:8000
```

Then: `cargo run -p coop-a2a --bin coop-gateway`

Auth for curls: `Authorization: Bearer agent-a-demo-key` (or `agent-b-demo-key`).

---

## Optional (defaults are fine for demos)

| Variable | Default | Purpose |
|----------|---------|---------|
| `COOP_PROCUREMENT_ORCHESTRATOR` | **on** | In-hub `procurement.sequence` |
| `COOP_PROCUREMENT_ORCHESTRATOR_ID` | `procurement-orchestrator` | Adapter id |
| `COOP_FLEETS_JSON` | demo fleet `procurement` if sequencer on | Fleet roster |
| `AGENTS_ROUTES_JSON` | built-in Lindle skill map | Override routes |
| `COOP_AGENTS_SKILLS` | all default Lindle skills | Filter / opaque skills |
| `MAS_AGENT_ID` | `mas` | Adapter id |
| `MAS_ROUTES_JSON` | built-in MAS map | Override routes |
| `COOP_PEERS_JSON` | none | Extra A2A peers |
| `COOP_MCP_URL` / `LINDLE_MCP_URL` + `MCP_SERVER_SECRET` | none | MCP adapter |
| `COOP_MCP_SKILLS` | `task.read` | MCP skills |
| `COOP_OIDC_*` / `COOP_MTLS_PROXY_HEADERS` | off | JWT / mTLS AuthN |

---

## Not required

| Concern | How it works without env |
|---------|---------------------------|
| Demo principals | Built-in keys in `ApiKeyDirectory::demo()` |
| Fleet for demos | Auto `procurement` when sequencer enabled |
| Sequencer | On unless `COOP_PROCUREMENT_ORCHESTRATOR=0` |
