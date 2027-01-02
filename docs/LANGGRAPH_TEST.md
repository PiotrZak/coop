# How to test LangGraph overlays (L1)

This is the hands-on check for the Redis skill overlay runner after L1c. Design: [LANGGRAPH.md](./LANGGRAPH.md). Plan: [LANGGRAPH_PLAN.md](./LANGGRAPH_PLAN.md).

L1c ships graph `g1` and two `agents-http` override bindings: `contract.draft` and `contract.dpa`. Gateway boot does **not** write those records. You connect `agents-http`, then PUT the graph and bindings. Compiled node kinds live in `crates/coop-graph/src/kinds/`.

L2 (DPA vs prior MSA) and L3 (`needs_clause_review`) are not in this slice.

---

## 1. Automated tests (no live Agents)

From the repo root:

```bash
cargo test -p coop-graph
cargo test -p coop-tests --test overlay -- --test-threads=1
COOP_REDIS_URL=redis://127.0.0.1:6379/0 cargo test -p coop-tests --test redis_plan
```

What these cover:

| Test | Expect |
| --- | --- |
| `g1_builds_sections_from_native_template` | G1 ingest → volume band → native port → `draft.sections` |
| `g1_requires_contract_id` | missing `contractId` fails the hop |
| `g1_draft_returns_template_fields_and_sections` | public overlay hop returns Agents fields plus `draft.sections` |
| `g1_native_port_does_not_reenter_overlay` | `bypass_overlay` calls native `contract.dpa` |
| `contract_request_stays_native_under_g1` | `contract.request` is still a native hop |
| `runner_off_falls_back_to_native_draft` | `COOP_GRAPH=0` returns the native Agents artifact |
| overlay tests from L1b | fill / override / card / write AuthZ / recursion / cross-fleet |

`--test-threads=1` keeps the `COOP_GRAPH=0` case from racing the other overlay tests.

---

## 2. What you need for a live hop

| Piece | Why |
| --- | --- |
| Redis | graphs, overlays, hop results |
| `coop-gateway` with this branch | overlay dispatch |
| Live Lindle Agents on a URL Coop can reach | G1 calls native `POST /agents/contract/draft` and `/dpa` |
| `contractId` on every G1 hop | missing id fails; Agents would otherwise mint a new id |

The compose `agents-stub` is an HTTP echo. It can pass `/health` during connect, and it cannot return `draftBody` / `clauses`. Use real Lindle Agents for the live G1 check.

Compose worker default is `COOP_DRY_RUN=1`. Dry-run stubs Temporal hops **before** Coop, so G1 does not run on `./scripts/demo-draft.sh` until you set `COOP_DRY_RUN=0` and restart the worker.

Local demo keys: `gateway-service-key` (writes), `operator-demo-key` (A2A hops). Overlay/graph writes need `agent:register` + High. With `COOP_DEV_ASSURANCE_RELAX=1`, the service key is enough.

---

## 3. Start Coop

Redis must be up (`redis-cli ping` → `PONG`). Then either compose or cargo.

**Cargo gateway** (talks to host Agents):

```bash
export COOP_REDIS_URL=redis://127.0.0.1:6379/0
export COOP_SECRETS_KEK=local-dev-kek-change-me
export COOP_DEV_ASSURANCE_RELAX=1
export COOP_URL=http://127.0.0.1:7090
cargo run -p coop-a2a --bin coop-gateway
```

**Compose** (`./scripts/up.sh`) publishes the gateway on `:7090`. After it connects the stub, reconnect live Agents (section 4). From inside compose, a host Agents process is `http://host.docker.internal:8080`.

Confirm:

```bash
curl -sS "$COOP_URL/health"
curl -sS http://127.0.0.1:8080/health    # live Agents, if that is your port
```

---

## 4. Connect `agents-http`

Skip fleet create if `procurement` already exists.

```bash
curl -sS -X POST "$COOP_URL/fleets" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"id":"procurement","name":"ProcureIQ"}'

# Cargo gateway + Agents on the host:
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{
    "kind": "agents_http",
    "id": "agents-http",
    "base_url": "http://127.0.0.1:8080",
    "auth_secret": "YOUR_AGENTS_SECRET",
    "fleet_id": "procurement"
  }'
```

Compose gateway + Agents on the host: use `"base_url":"http://host.docker.internal:8080"`.

`operator-demo-key` must be denied on connect and on graph writes:

```bash
curl -sS -o /dev/null -w "%{http_code}\n" -X PUT "$COOP_URL/graphs/g1" \
  -H "Authorization: Bearer operator-demo-key" \
  -H "Content-Type: application/json" \
  -d '{"id":"g1","entry":"ingest","max_steps":16,"nodes":[],"edges":[]}'
# expect 403
```

---

## 5. Write graph `g1` and the two bindings

Canonical definitions live in `crates/coop-graph/src/g1.rs`. PUT replaces by id.

```bash
curl -sS -X PUT "$COOP_URL/graphs/g1" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{
    "id": "g1",
    "entry": "ingest",
    "max_steps": 16,
    "nodes": [
      { "id": "ingest", "kind": "ingest" },
      { "id": "band", "kind": "volume_band" },
      { "id": "templates", "kind": "port", "port": "native_draft" },
      { "id": "sections", "kind": "draft_sections" }
    ],
    "edges": [
      { "from": "ingest", "to": "band" },
      { "from": "band", "to": "templates" },
      { "from": "templates", "to": "sections" },
      { "from": "sections", "to": "done" }
    ]
  }'

curl -sS -X PUT "$COOP_URL/agents/agents-http/overlays/contract.draft" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{
    "agent": "agents-http",
    "skill": "contract.draft",
    "graph": "g1",
    "mode": "override",
    "ports": {
      "native_draft": {
        "agent": "agents-http",
        "skill": "contract.draft",
        "bypass_overlay": true
      }
    }
  }'

curl -sS -X PUT "$COOP_URL/agents/agents-http/overlays/contract.dpa" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{
    "agent": "agents-http",
    "skill": "contract.dpa",
    "graph": "g1",
    "mode": "override",
    "ports": {
      "native_draft": {
        "agent": "agents-http",
        "skill": "contract.dpa",
        "bypass_overlay": true
      }
    }
  }'
```

Read back:

```bash
curl -sS "$COOP_URL/graphs/g1" -H "Authorization: Bearer operator-demo-key"
curl -sS "$COOP_URL/agents/agents-http/overlays" -H "Authorization: Bearer operator-demo-key"
curl -sS "$COOP_URL/.well-known/agent.json" | python3 -c 'import json,sys; c=json.load(sys.stdin); print([s for s in c["skills"] if s["id"] in ("contract.draft","contract.dpa")])'
```

Expect the card entries for `contract.draft` and `contract.dpa` to include `"overlay": true`.

Redis (optional):

```bash
redis-cli GET coop:graph:g1
redis-cli GET coop:overlay:agents-http:contract.draft
redis-cli SMEMBERS coop:index:overlays
```

---

## 6. Call G1 through `POST /a2a`

Use one `contractId` for request, draft, and dpa.

```bash
CID="ctr-g1-1"

curl -sS -X POST "$COOP_URL/a2a" \
  -H "Authorization: Bearer operator-demo-key" \
  -H "Content-Type: application/json" \
  -d "{
    \"jsonrpc\": \"2.0\",
    \"id\": \"req-1\",
    \"method\": \"message/send\",
    \"params\": {
      \"skill\": \"contract.request\",
      \"target_agent\": \"agents-http\",
      \"message\": { \"role\": \"user\", \"parts\": [{ \"kind\": \"data\", \"data\": {
        \"tenantId\": \"nvidia\",
        \"contractId\": \"$CID\",
        \"recordCount\": 50000,
        \"dataCategories\": [\"commercial\"],
        \"purpose\": \"Pilot spend analytics\"
      }}]}
    }
  }"
```

`contract.request` stays native. The artifact name should look like `agents_http_contract.request`, not `overlay_contract.request`.

```bash
curl -sS -X POST "$COOP_URL/a2a" \
  -H "Authorization: Bearer operator-demo-key" \
  -H "Content-Type: application/json" \
  -d "{
    \"jsonrpc\": \"2.0\",
    \"id\": \"draft-1\",
    \"method\": \"message/send\",
    \"params\": {
      \"skill\": \"contract.draft\",
      \"target_agent\": \"agents-http\",
      \"message\": { \"role\": \"user\", \"parts\": [{ \"kind\": \"data\", \"data\": {
        \"tenantId\": \"nvidia\",
        \"contractId\": \"$CID\",
        \"recordCount\": 50000,
        \"dataCategories\": [\"commercial\"],
        \"purpose\": \"Pilot spend analytics\"
      }}]}
    }
  }" | python3 -m json.tool
```

Expect:

- `result.artifact.name` = `overlay_contract.draft`
- `result.artifact.data.contractId` = `ctr-g1-1`
- `result.artifact.data.draftBody` (and usually `clauses`) from native Agents
- `result.artifact.data.draft.sections` as a non-empty array
- `result.artifact.data.native_draft` is the nested native template payload
- `result.artifact.data.volumeBand` is `medium` for `recordCount` 50000

Repeat with `skill: contract.dpa` and the same `contractId`. Artifact name should be `overlay_contract.dpa`. L1c does **not** yet compare DPA vs MSA.

Missing `contractId` must fail the draft hop:

```bash
# omit contractId from the draft body above → JSON-RPC error mentioning contractId
```

---

## 7. Runner off (native fallback)

Restart the gateway with `COOP_GRAPH=0`, leave the Redis bindings in place, and repeat the `contract.draft` curl.

Expect a native Agents task (`agents_http_contract.draft`) with `draftBody` and **no** `draft.sections`. Then unset `COOP_GRAPH` and restart to turn G1 back on.

---

## 8. Temporal `ContractPipeline` (optional)

This checks that G1 is still one hop and Temporal still waits.

1. Live Agents connected, `g1` + both bindings written.
2. Worker **`COOP_DRY_RUN=0`** (compose default is `1`; dry-run never calls G1).
3. Start with an explicit `run_key`. ContractPipeline uses that value as `contractId` on every draft hop.

HTTP start (`fleet:run.start` is Medium+; local relax + service key works):

```bash
curl -sS -X POST "$COOP_URL/fleets/procurement/runs" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{
    "workflow": "ContractPipeline",
    "company": "Acme",
    "tenant_id": "nvidia",
    "run_key": "ctr-g1-1"
  }'
```

Then:

- Temporal UI: `http://127.0.0.1:8088` — workflow waits at `human.review_drafts`
- Hop artifacts for draft/dpa should contain `draft.sections`
- `contract.request` hop stays native

`./scripts/demo-draft.sh` uses the dry-run worker path unless you change compose env. It is not a G1 check.

L3 will add `needs_clause_review` and `GateDecision(changes)` re-running G1 with `review_comment`. That is not required to pass L1c.

---

## 9. What success looks like

- Graph and overlay writes without `agent:register` → 403
- Card marks `contract.draft` / `contract.dpa` overlay
- `contract.request` native; draft/dpa overlay with native bypass
- Same `contractId` on all three hops
- Overlay artifact has Agents template fields **and** `draft.sections`
- `COOP_GRAPH=0` returns the pre-overlay Agents artifact
- Temporal still owns the wait at `human.review_drafts`

If connect succeeds against the compose stub, live draft will not look like G1. Point `agents-http` at Lindle Agents and retry section 6.
