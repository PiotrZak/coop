# Coop

A2A **auth hub**: callers authenticate here; Coop checks identity, assurance, RBAC, and fleet membership, and routes one skill to a registered adapter (Lindle `agents-http`, MAS, MCP, peers, or the demo-only sequencer). Deal truth stays in Lindle; durable waits stay in Temporal.

## Documentation

| Category | Doc | Covers |
|----------|-----|--------|
| **Architecture** | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Bounded contexts, crate map, request flow, skill catalogs, Coop5 layers |
| **Security & Data** | [docs/SECURITY_AND_DATA.md](docs/SECURITY_AND_DATA.md) | Identity, assurance vs authority, provisioning API, fleets, Redis `schema=2`, Iris eval |
| **Workflows & Procurement** | [docs/WORKFLOWS.md](docs/WORKFLOWS.md) | Operating model, Temporal workflows, LangGraph boundary, MCP backends, live & planned flows, orchestrator guards |
| **Operations** | [docs/OPERATIONS.md](docs/OPERATIONS.md) | Env vars, connect-first curls, health probes, GCP/Terraform, Temporal Cloud, CI/CD |
| **Roadmap** | [docs/ROADMAP.md](docs/ROADMAP.md) | Consolidated backlog across all 6 workstreams + open decisions |

```mermaid
flowchart LR
  Caller["Operator / Service / Temporal"] -->|"POST /a2a"| GW["coop-gateway\nAuthN · Assurance · RBAC · Fleet"]
  GW --> L["agents-http → Lindle"]
  GW --> M["mas → MultiAgentSystem"]
  GW --> MCP["mcp (Lindle · Pipeworx · bridges)"]
  GW --> SEQ["procurement-orchestrator (demo)"]
  Redis[("Redis store (schema=2)")] --> GW
```

---

## Quick start

### Docker (Coop + Temporal)

```bash
./scripts/up.sh          # Redis + coop-gateway :7090 + Temporal :7233 / UI :8088 + worker
./scripts/demo-draft.sh  # ContractPipeline draft → approve gate
./scripts/down.sh
```

```bash
curl -s http://127.0.0.1:7090/health   # liveness
curl -s http://127.0.0.1:7090/ready    # Redis · Temporal · agents · MCP connectors (503 if not ready)
```

### Local cargo

```bash
cargo run -p coop-a2a --bin coop-gateway   # http://127.0.0.1:7090/
```

### Connect a backend (runtime)

Gateway boots with empty backends; env `AGENTS_*` / `MAS_*` / `COOP_FLEETS_JSON` are ignored. Demo keys: `admin-demo-key` (Admin), `gateway-service-key` (Service), `operator-demo-key` (Operator), `reader-demo-key` (Reader).

```bash
curl -sS -X POST http://127.0.0.1:7090/agents/connect \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"kind":"agents_http","base_url":"http://127.0.0.1:8080","auth_secret":"…","fleet_id":"procurement"}'
```

### Procurement MCPs & demo sequences

- Local stack + bridges + smoke: `./scripts/up-procurement-mcp.sh` then `./scripts/run-capability-journey-acme.sh`.
- Full tool catalog, briefing/fallback rules, planned action flows, and orchestrator guards (Issues [#46](https://github.com/PiotrZak/coop/issues/46)–[#61](https://github.com/PiotrZak/coop/issues/61)): **[docs/WORKFLOWS.md](docs/WORKFLOWS.md)**.

```bash
# Example: 5-hop market scan or tenant.renewal_watch (pass data.tenant_id)
curl -sS -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer gateway-service-key' -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"scan","method":"message/send","params":{
    "skill":"procurement.sequence",
    "target_agent":"procurement-orchestrator",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "on":"risk.renewal.market_scan",
      "data":{"tenant_id":"acme","limit":5}
    }}]}
  }}'
```

Recipes live in [`crates/coop-recipes`](crates/coop-recipes/src/lib.rs). Hop/result JSON is written to `coop:result:{task_id}`.

---

## Crates

| Crate | Role |
|-------|------|
| `coop-domain` | RBAC · Assurance · A2A types · Fleet |
| `coop-registry` | Skill→route catalogs · skill→scope · `RegistryConfig` |
| `coop-recipes` | Shared hop tables & briefing/payload helpers |
| `coop-identity` | AuthN (secret / OAuth2 / OIDC / mTLS) |
| `coop-store` | Redis hub store (auth · agents · fleets · results · runs · audit) |
| `coop-a2a` | Routing gateway + adapters (+ demo sequencer) |
| `coop-temporal` | Temporal worker (`PrePilotAnalysis` · `TenantOnboarding` · `ContractPipeline`) |
| `coop-tests` | Integration & invariant tests |

Apache-2.0
