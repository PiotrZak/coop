# Plan — Procurement MCPs on Coop

**Status:** v0 connect + CI smokes  
**Spine:** [FLEET.md](./FLEET.md) · [ENV.md](./ENV.md) · [PLAN_EXA.md](./PLAN_EXA.md) (same HTTP MCP adapter)

Coop’s MCP adapter is **Streamable HTTP only**. Connect servers that are hosted HTTP **as-is**, or stdio servers **behind an HTTP bridge**.

## Roster (fleet `procurement`)

| Backend id | Role | Upstream | Path |
|------------|------|----------|------|
| `mcp-lindle` | **Source** — tenant Neo4j graph | Lindle `/mcp` | `{AGENTS_SERVICE_URL}/mcp` (+ `X-Tenant-ID`) |
| `pipeworx` | **Sink** — live OCDS | [pipeworx-io/mcp-open-contracting](https://github.com/pipeworx-io/mcp-open-contracting) | Hosted `https://gateway.pipeworx.io/open-contracting` |
| `mcp-open-contracting` | Alias of Pipeworx (same URL/skills) | same | same |
| `mcp-enterprise-proc` | Sink — policy/RFQ/budget (Kendrickjr) | [kendrickjr/procurement-mcp-server](https://github.com/kendrickjr/procurement-mcp-server) | Stdio → HTTP bridge |
| `mcp-zavora-proc` | Sink — S2P sandbox (37 tools) | [zavora-ai/mcp-procurement](https://github.com/zavora-ai/mcp-procurement) | Stdio → HTTP bridge |
| `mcp-zavora-supplier` | Sink — SRM sandbox (34 tools) | [zavora-ai/mcp-supplier](https://github.com/zavora-ai/mcp-supplier) | Stdio → HTTP bridge |

Never reuse bare id `mcp` when connecting more than one. Recipe hops use `mcp-lindle` + `pipeworx`.

**Tool / skill catalog (what each MCP does):** see [README — Procurement MCP tools / skills](../README.md#procurement-mcp-tools--skills). Defaults when `skills` omitted on connect: `default_mcp_skills` in [`connect.rs`](../crates/coop-a2a/src/connect.rs).

## Connect

```bash
# Pipeworx (Bearer; optional PIPEWORX_API_KEY, else anonymous)
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{
    "kind":"mcp","id":"mcp-open-contracting",
    "base_url":"https://gateway.pipeworx.io/open-contracting",
    "auth_secret":"'"${PIPEWORX_API_KEY:-anonymous}"'",
    "auth_style":"bearer","fleet_id":"procurement",
    "skills":["oc_coverage","oc_tender_search","oc_recent","oc_process_history"]
  }'
```

Bridged servers: set `base_url` to the bridge (`http://127.0.0.1:…` or compose DNS), `auth_style` as the bridge expects (`bearer` or `mcp_secret`).

Recipe: [`scripts/connect-procurement-mcps.sh`](../scripts/connect-procurement-mcps.sh).

## Smoke tests

| Test | Skill |
|------|--------|
| `smoke_mcp_open_contracting` | `oc_coverage` |
| `smoke_mcp_enterprise_proc` | `search_policy` |
| `smoke_mcp_zavora_proc` | `supplier_list` |
| `smoke_mcp_zavora_supplier` | `list_suppliers` |
| `smoke_mcp_a2a_denies_non_member_target` | negative AuthZ |

CI uses an in-process mock Streamable-HTTP MCP (no Docker/network):

```bash
cargo test -p coop-a2a --bin coop-gateway smoke_mcp
```

## Bridges (local)

Compose overlay [`docker-compose.procurement-mcp.yml`](../docker-compose.procurement-mcp.yml) runs three Streamable-HTTP fronts on `:7801`–`:7803` (default: [`scripts/mock_mcp_http.py`](../scripts/mock_mcp_http.py) stand-ins). Replace with a real stdio→HTTP proxy when Kendrickjr / Zavora binaries are available.

**One-shot local flow** (stack + bridges + live Lindle for tenant `acme` + MCP connect/smokes):

```bash
# .env: AGENTS_SERVICE_URL, AGENTS_INTERNAL_SECRET, PIPEWORX_API_KEY, LINDLE_TENANT_ID=acme
./scripts/up-procurement-mcp.sh
# Basic journey: mcp-lindle pulls → pipeworx oc_coverage → oc_tender_search
./scripts/run-capability-journey-acme.sh
```

Event `capability.journey.basic` (no MAS). Full `capability.journey` needs `mcp-lindle` + `mas` (`DRY_RUN_FULL=1` plans hops).

Manual:

```bash
docker compose -f docker-compose.yml -f docker-compose.procurement-mcp.yml \
  --profile procurement-mcp up -d
# URLs must be reachable from inside the coop-gateway container:
export MCP_ENTERPRISE_PROC_URL=http://mcp-enterprise-proc:8080
export MCP_ZAVORA_PROC_URL=http://mcp-zavora-proc:8080
export MCP_ZAVORA_SUPPLIER_URL=http://mcp-zavora-supplier:8080
./scripts/connect-procurement-mcps.sh
```

Live Pipeworx (network): `cargo test -p coop-a2a --bin coop-gateway live_mcp_open_contracting -- --ignored --nocapture`

## Non-goals (v0)

- Stdio inside `coop-gateway`
- Temporal / journey hop wiring
- Replacing Lindle as deal SoR
