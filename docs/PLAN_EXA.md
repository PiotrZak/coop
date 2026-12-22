# Plan — Exa.ai as a Coop system backend

**TODO (checklist):** [TODO_PLATFORM.md](./TODO_PLATFORM.md) · **Index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md)

**Status:** v0 adapter via connect-first MCP  
**Spine:** [ARCHITECTURE.md](./ARCHITECTURE.md) · [ENV.md](./ENV.md) · [FLEET.md](./FLEET.md) · [ORCHESTRATOR.md](./ORCHESTRATOR.md) · [PLAN_MCP_PROCUREMENT.md](./PLAN_MCP_PROCUREMENT.md)  
**External:** [Exa MCP](https://exa.ai/docs/get-started/exa-mcp) · [Search API](https://exa.ai/docs/search/quickstart) · `https://mcp.exa.ai/mcp`  
**Related OAuth MCP:** [TODO_STACKOVERFLOW_MCP.md](./TODO_STACKOVERFLOW_MCP.md) (Stack Overflow — different auth model)

## Verdict

Exa fits Coop as another **registered system adapter** — same pattern as Lindle MCP (`mcp-lindle`) and Pipeworx (`pipeworx`). Coop stays AuthN/Z + route; Exa owns web search / fetch. Deal truth stays in Lindle.

```text
speakers (agent-a / agent-b / Temporal)
        │  POST /a2a  (skill + target_agent)
        ▼
   coop-gateway  ── AuthN · Trust · RBAC
        │
        ├── agents-http  → Lindle
        ├── mas          → MAS
        ├── mcp-lindle / pipeworx / exa → Streamable HTTP MCP
        └── procurement-orchestrator → sibling hops
```

## How it matches Coop layers

| Coop layer | Exa mapping |
|------------|-------------|
| **Identity** | Callers still use Coop principals (demo keys / OIDC / mTLS). Exa API key is an optional **adapter secret**, not a speaker. |
| **Fleet** | Exa is `role: system` (invoked), never `agent` (speaker). Connect with `fleet_id=procurement`. |
| **Hub** | `message/send` → skill → `target_agent=exa` → `McpClient`. |
| **Adapter** | Existing `AgentBackendKind::Mcp` → hosted MCP. No Exa SDK. |
| **Upstream** | `https://mcp.exa.ai/mcp` — POST works **without** a trailing slash only (`/mcp/` → 404). See [URL form](#url-form-and-tenant-header). |
| **Deal data** | None in Coop — search payloads are opaque; hub may persist the `/a2a` artifact to `coop:result:*`. |

### What Coop is / is not (unchanged)

| Coop **does** | Coop **does not** |
|---------------|-------------------|
| Broker A2A calls to Exa tools | Store Exa results / indexes as SoT |
| Enforce RBAC on search skills (`tool:invoke`) | Own vendor-intel domain models |
| Advertise Exa skills passed on connect | Run Exa OAuth browser flows in-gateway |
| Back `capability.journey` `1.discover` (caller-supplied query) | Put Exa on contract.pipeline by default |

## Preferred design — option A (MCP)

Reuse [`McpClient`](../crates/coop-a2a/src/adapters/mcp/mod.rs): skill name = MCP tool name; body = message `data` → `tools/call`.

| Exa MCP tool | Coop skill | v0? |
|--------------|------------|-----|
| `web_search_exa` | `web_search_exa` | yes |
| `web_fetch_exa` | `web_fetch_exa` | yes |
| `web_search_advanced_exa` | `web_search_advanced_exa` | no (opt-in later) |
| `agent_run` / `agent_run_status` | same | later (billable; needs key or OAuth) |

Gateway boot does **not** seed Exa from env. Register like other MCPs:

```bash
# Keyless (Exa free rate limit for search/fetch)
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{
    "kind":"mcp","id":"exa",
    "base_url":"https://mcp.exa.ai/mcp",
    "auth_secret":"",
    "auth_style":"bearer",
    "fleet_id":"procurement",
    "skills":["web_search_exa","web_fetch_exa"]
  }'

# With an Exa API key (Bearer). x-api-key also works upstream; Coop uses existing bearer style.
# "auth_secret":"'"$EXA_API_KEY"'"
```

Then call through the hub:

```bash
curl -s -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer gateway-service-key' \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"1","method":"message/send","params":{
    "skill":"web_search_exa",
    "target_agent":"exa",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "query":"EU battery policy latest filings"
    }}]}
  }}'
```

### Auth

Hosted Exa MCP supports:

| Mode | Coop v0 |
|------|---------|
| Keyless search/fetch | `auth_secret: ""` — no upstream auth headers |
| API key | `auth_style: "bearer"` → `Authorization: Bearer $EXA_API_KEY` |
| Interactive OAuth (`?login`) | out of scope (no browser OAuth in `coop-gateway`) |

Do **not** use `mcp_secret` for Exa (`X-MCP-Secret` is Lindle-oriented). Do **not** add `AuthStyle::ApiKeyHeader` unless a later host requires `x-api-key` only. Current Exa MCP accepts Bearer **or** `x-api-key`.

Callers still AuthN to Coop. Redis needs `COOP_SECRETS_KEK` when a non-empty Exa key is persisted.

### URL form and tenant header

Probed against the live hosts (Dec 2026): Lindle `…/mcp` answers **307 → `http://…/mcp/`** (scheme downgrade), so only `/mcp/` works; hosted Exa is the opposite (`/mcp` 200, `/mcp/` 404); Zavora, enterprise and Pipeworx accept both. One URL rule cannot fit all, so `McpClient`:

- POSTs the legacy `…/mcp/` first (unchanged for every pre-Exa host);
- on **HTTP 404 only** retries `…/mcp`, then remembers the form that worked (Exa pays one extra request per gateway process);
- never retries on any other status (a 5xx may have been processed).

`X-Tenant-ID` is for our own MCPs. A backend whose skills are **all** Exa tools is a third party, so the header is omitted (also on `initialize`). Mixed or unknown skill sets keep the old behaviour.

### Query and supplier names (decision)

`1.discover` takes whatever `query` the **caller** puts in `steps["1.discover"]`. Coop does not derive it from Lindle rows, so tenant supplier names reach Exa only when a caller deliberately writes them into the query. Deriving it automatically (like Pipeworx's per-supplier tender search) is possible later but needs an explicit data-egress sign-off.

### Fallback — option B (`ExaHttp`)

Only if MCP auth / SSE / initialize is awkward: `AgentBackendKind` + skill→`POST /search` routes (same shape as `MasHttp`). Not used in v0.

### Non-default — option C

Lindle/MAS call Exa internally; Coop never registers Exa. Use when hub attribution on research hops is not required.

## Procurement placement

| Journey | Exa? |
|---------|------|
| **Capability journey — Discover** | **Wired:** hop `1.discover` → `target_agent=exa`, skill `web_search_exa`. Replaces the old `mas` / `clutch.read` hop, which MAS never routed (it failed every full run). |
| Analyze / Decide / Negotiate / Act / Audit | No — Lindle + MAS. |
| **Contract pipeline** | No by default. |

```text
capability.journey
  0 pull/push ──► 1.discover ──► target_agent=exa · web_search_exa
                       └──► Analyze → Decide → … (unchanged)
```

Recipe: [`coop-recipes/src/lib.rs`](../crates/coop-recipes/src/lib.rs) (`capability_journey`).

Behaviour to know:

| Topic | Behaviour |
|-------|-----------|
| **Query** | Caller supplies it: `steps["1.discover"].query` (preferred) or shared `data.query`. No query → the hop fails early with ``missing required argument `query` `` (Exa is never called). |
| **Args** | Sequencer allowlist: `web_search_exa` → `query`, `numResults`, `objective`; `web_fetch_exa` → `urls`, `maxCharacters`, `offset`. Other keys are dropped. |
| **Rate limit** | Keyless Exa has a low free limit; a 429 comes back as `isError` and fails the hop. Connect with `EXA_API_KEY` for real runs. |
| **Not connected** | `exa` absent / lacking the skill → hop error (live) or `planned_missing_agent` / `planned_unsupported_skill` (dry-run). |
| **Egress** | v0 sends only the caller's query. Per-supplier `foreach` fan-out is deferred (it would send vendor names to Exa). |

## Smoke tests

CI uses an in-process mock Streamable-HTTP MCP (no live Exa):

```bash
cargo test -p coop-a2a --bin coop-gateway smoke_mcp
```

| Test | Notes |
|------|--------|
| `smoke_mcp_exa` | connect `id=exa`, empty secret, skills `web_search_exa` + `web_fetch_exa` |
| `smoke_mcp_exa_bearer_key` | same with a dummy Bearer secret |

Live (network; key optional):

```bash
cargo test -p coop-a2a --bin coop-gateway live_mcp_exa -- --ignored --nocapture
# optional: EXA_API_KEY=…  EXA_MCP_URL=https://mcp.exa.ai/mcp
```

## Non-goals (v0)

- No Exa SDK crate dependency
- No OAuth-in-browser inside `coop-gateway` (server uses keyless or API key)
- No Exa persistence in Coop beyond existing `/a2a` result store
- No replacing Lindle `investigate` / `correlate` with Exa
- No per-supplier Discover fan-out (`foreach`) — deferred, data-egress decision
- No `agent_run`

## Decision log

| Question | Choice |
|----------|--------|
| A MCP / B REST / C leave in Lindle? | **A** |
| Backend id `exa` vs reuse `mcp`? | **`exa`** |
| Registration | **connect-first** `POST /agents/connect` (no env boot seed) |
| Auth | **`bearer`**, empty secret allowed (keyless) |
| `agent_run` in v0? | **no** |
| Discover hop? | **yes, later approved:** replaces unrouted `mas` `clutch.read` with `exa` `web_search_exa` (caller-supplied query; no `foreach`) |
| Skills | `web_search_exa`, `web_fetch_exa` |
| RBAC | `tool:invoke` |
| Fleet | `procurement`; omit `for_agent` |
| MCP URL form | **Legacy `/mcp/` first, fall back to `/mcp` on 404, remember** (replaces "never force a slash", which broke Lindle) |
| `X-Tenant-ID` to Exa | **omitted** when every backend skill is an Exa tool |
| Source of the Discover query | **caller** (`steps["1.discover"]`); no derivation from Lindle names |
| Keyless in practice | OK for smoke tests; set `EXA_API_KEY` for real runs (free tier rate-limits within ~2 calls). A literal `anonymous` secret is **not** keyless — Exa answers 401 Invalid API key |
