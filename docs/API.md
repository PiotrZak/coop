# Coop Gateway API, Agent Registration & Trust Guide

This document describes the HTTP / A2A JSON-RPC API served by `coop-gateway` (`coop-a2a`), how to register backend agents via `POST /agents/connect`, and how Coop's trust, assurance, and RBAC model works. Graph and overlay endpoints persist Redis skill overlays; see [LANGGRAPH.md](./LANGGRAPH.md). Hands-on G1 curls: [LANGGRAPH_TEST.md](./LANGGRAPH_TEST.md).

---

## 1. Endpoint Reference

| Method & Path | AuthN / Min Assurance | Scope | Purpose |
| --- | --- | --- | --- |
| `GET /.well-known/agent.json` | Public | — | A2A Agent Card (advertised skills & MCP connectors) |
| `GET /health` | Public | — | Liveness probe |
| `GET /ready` | Public | — | Readiness probe (Redis + connected adapters) |
| `GET /whoami` | Any valid credential (`Low+`) | — | Inspect resolved `Principal`, `roles`, `assurance`, and `identity_revision` |
| `POST /a2a` | Any valid credential (`Low+`) | Derived from `skill` | A2A JSON-RPC 2.0 `message/send` dispatch (one hop) |
| `POST /agents/connect` | `High` (mTLS; or `COOP_DEV_ASSURANCE_RELAX=1` in dev) | `agent:register` | Health-check, discover (MCP `tools/list`), and register a backend |
| `PUT /graphs/{id}` | `High` | `agent:register` | Create or replace a graph definition, then compile |
| `GET /graphs/{id}` | `Low+` | `agent:read` | Read a graph definition |
| `DELETE /graphs/{id}` | `High` | `agent:register` | Delete a graph if no overlay still binds it |
| `PUT /agents/{id}/overlays/{skill}` | `High` | `agent:register` | Create or replace a skill overlay binding |
| `GET /agents/{id}/overlays` | `Low+` | `agent:read` | List overlay bindings for one agent |
| `DELETE /agents/{id}/overlays/{skill}` | `High` | `agent:register` | Remove a skill overlay binding |
| `POST /identity/principals` | `High` | `policy:write` | Create a principal (`identity_revision = 1`) |
| `GET /identity/principals/{id}` | `Low+` | `audit:read` | Read principal + linked credential refs |
| `PATCH /identity/principals/{id}` | `High` | `policy:write` | Update principal & bump `identity_revision` |
| `POST /identity/principals/{id}/credentials/api` | `High` | `policy:write` | Mint a new API key (returned once) |
| `POST /identity/credentials/api/{hash}/revoke` | `High` | `policy:write` | Revoke an API key by SHA-256 hash |
| `GET /fleets` | `Medium+` | `fleet:read` | List fleets |
| `POST /fleets` | `High` | `fleet:create` | Create a fleet |
| `GET /fleets/{id}` | `Medium+` | `fleet:read` | Get fleet roster & revision |
| `PATCH /fleets/{id}` | `High` | `fleet:manage` | Update fleet status/name |
| `PUT /fleets/{id}/members/{agent}` | `High` | `fleet:member.manage` | Add/activate a system member on a fleet |
| `DELETE /fleets/{id}/members/{agent}` | `High` | `fleet:member.manage` | Suspend/remove a member from a fleet |
| `POST /fleets/{id}/runs` | `Medium+` | `fleet:run.start` | Start a Temporal workflow (`PrePilotAnalysis`, `TenantOnboarding`, `ContractPipeline`) |
| `POST /fleets/{id}/runs/{workflow_id}/signal` | `Medium+` | `fleet:run.signal` | Send `GateDecision` or `AnswerBatch` signal |
| `GET /fleets/{id}/runs/{workflow_id}` | `Medium+` | `fleet:run.read` | Query workflow run status |

---

## 2. A2A Protocol (`POST /a2a`)

Coop exposes A2A over JSON-RPC 2.0 at `POST /a2a` (`crates/coop-a2a/src/http/routing.rs`). Currently `message/send` is supported.

### Request Format

```json
{
  "jsonrpc": "2.0",
  "id": "req-1",
  "method": "message/send",
  "params": {
    "skill": "contract.draft",
    "target_agent": "agents-http",
    "fleet_id": "procurement",
    "message": {
      "role": "user",
      "parts": [
        {
          "kind": "data",
          "data": {
            "tenant_id": "acme",
            "company": "Acme Corp"
          }
        }
      ]
    }
  }
}
```

- **`params.skill`** (required): skill identifier to route.
- **`params.target_agent`** (optional): pin dispatch to a specific registered backend ID; if omitted, Coop selects the highest-priority (lowest `priority` number) backend supporting `skill`.
- **`params.fleet_id`** (optional): fleet scope for authorization (`Scope` + active membership check).
- **`params.message`**: A2A `Message` containing `parts` (`kind: "data"` or text).

### Skill → AuthZ Scope Mapping (`coop-registry::for_skill`)

| Skill Pattern | Required `Scope` | Min Assurance |
| --- | --- | --- |
| `agent.register`, `agents.connect` | `agent:register` | `High` |
| `*.read` | `task:read` | `Low` |
| `*.consult` | `agent:consult` | `Low` |
| `peer.message` | `tool:invoke` | `Low` |
| Any other skill | `task:execute` | `Low` |

### Example `curl`

```bash
curl -sS -X POST "$COOP_URL/a2a" \
  -H "Authorization: Bearer $COOP_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "jsonrpc": "2.0",
    "id": "1",
    "method": "message/send",
    "params": {
      "skill": "oc_coverage",
      "target_agent": "pipeworx",
      "fleet_id": "procurement",
      "message": { "role": "user", "parts": [{ "kind": "data", "data": {} }] }
    }
  }'
```

### Error Codes

| HTTP Status | JSON-RPC Code | Meaning |
| --- | --- | --- |
| `401 Unauthorized` | `-32001` | Missing, invalid, revoked, or conflicting credentials; disabled principal; `identity_mapping_missing` |
| `403 Forbidden` | `-32003` | `permission_denied`, `assurance_insufficient`, `not_fleet_member`, `target_not_fleet_member`, `fleet_suspended` |
| `503 Service Unavailable` | `-32004` | Identity / Redis backend unavailable (`stale_authorization_state`) |
| `200 OK` (error) | `-32601` | Unsupported JSON-RPC method (anything other than `message/send`) |

---

## 3. Registering an Agent (`POST /agents/connect`)

Coop boots with **no hardcoded backend URLs**. Register Lindle, MAS, MCP servers, or A2A peers dynamically via `POST /agents/connect` (`crates/coop-a2a/src/connect.rs`).

### Requirements
- Caller must hold `Scope::AgentRegister` (`Role::Service` or `Role::Admin`) with **`AssuranceLevel::High`** (mTLS in production; `SharedSecret` passes locally only if `COOP_DEV_ASSURANCE_RELAX=1`).
- Upstream backend must pass a readiness/health check before Coop commits it to runtime memory and Redis (`COOP_SECRETS_KEK` encrypts `auth_secret` in Redis).

### Request Fields

| Field | Required | Description |
| --- | --- | --- |
| `base_url` | Yes | Upstream base URL (trailing `/` trimmed) |
| `auth_secret` | Yes (except `mcp`) | Outbound secret/token injected by Coop when calling the backend |
| `kind` | No (default `agents_http`) | `agents_http` (Lindle), `mas`, `mcp`, or `a2a_peer` (`peer`) |
| `id` | No | Backend ID / `target_agent` (defaults: `agents-http`, `mas`, `mcp`, `peer`) |
| `skills` | No | Explicit skill list (optional for `mcp` — discovered via `tools/list`) |
| `fleet_id` | No | If set, ensures this backend is an active `FleetAgent` member of `fleet_id` |
| `for_agent` | No | MCP only: advertises which agent this MCP connector supports on the Agent Card |
| `auth_style` | No | MCP only: `mcp_secret` (default) or `bearer` (e.g. hosted Pipeworx) |
| `default_tenant_id` | No | Default `{tenantId}` fallback for Lindle path templates |

### Examples

**Connect an MCP server (auto-discovers tools via `tools/list`):**
```bash
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer $COOP_SERVICE_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "kind": "mcp",
    "id": "pipeworx",
    "base_url": "https://gateway.pipeworx.io/open-contracting",
    "auth_secret": "",
    "auth_style": "bearer",
    "fleet_id": "procurement"
  }'
```

**Connect Lindle (`agents_http`) or MAS (`mas`):**
```bash
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer $COOP_SERVICE_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "kind": "agents_http",
    "id": "agents-http",
    "base_url": "https://lindle-agents.example.com",
    "auth_secret": "$LINDLE_INTERNAL_SECRET",
    "fleet_id": "procurement",
    "default_tenant_id": "acme"
  }'
```

For sharing a read-only Claude-backed MCP endpoint against Lindle marketing docs on an isolated fleet (without sending raw Anthropic keys to Coop), see [MARKETING_SHARING.md](./MARKETING_SHARING.md).

---

## 4. How Trust Works (`AssuranceLevel`, RBAC & Fleet Roster)

Coop enforces a strict separation between **how strongly a caller proved their identity** (`AssuranceLevel`) and **what permissions their role grants** (`Scope`):

> **Core invariant:** *Proof never grants authority, and roles never raise assurance.*

### Step 1 — Authentication (`IdentityProof` → `AssuranceLevel`)

Implemented in `coop-identity` and `crates/coop-domain/src/trust.rs`:

| AuthN Method (`IdentityProof`) | `AssuranceLevel` | Notes |
| --- | --- | --- |
| `SharedSecret` (Bearer API key / `x-api-key`) | `Low` | SHA-256 hashed lookup in `coop:auth:credential:api:{hash}` |
| `OAuth2` / `OpenIdConnect` (JWT) | `Medium` | Verified against JWKS/issuer/audience; principal mapped by `sub` |
| `Mtls` (client cert / trusted proxy headers) | `High` | Subject / `CN=` lookup in `coop:auth:credential:mtls:{subject}` |

- Presenting conflicting credentials (e.g. JWT + API key, or mTLS + API key) is rejected (`401`).
- Disabled principals (`PrincipalStatus::Disabled`) or revoked/disabled credentials fail closed (`401`).

### Step 2 — RBAC (`Role` → `Scope`)

Implemented in `crates/coop-domain/src/rbac.rs`:

| Role | Granted Scopes |
| --- | --- |
| `Reader` | `agent:read`, `task:read`, `message:read`, `fleet:read`, `fleet:run.read` |
| `Consultant` | `Reader` + `agent:consult` |
| `Operator` | `Consultant` + `task:create`, `task:execute`, `tool:invoke`, `fleet:run.start`, `fleet:run.signal` |
| `Service` | Same `ACT` scopes as `Operator`, plus `agent:register` (scoped to `fleet_ids` grants) |
| `Admin` | `Reader` + `agent:register`, `agent:delete`, `policy:write`, `audit:read`, `fleet:create`, `fleet:manage`, `fleet:member.manage` (**note:** `Admin` does **not** include `Operator` execution scopes like `task:execute` or `fleet:run.signal`) |

### Step 3 — Minimum Assurance per Scope (`Scope::min_assurance`)

Even if a caller's `Role` includes a `Scope`, the request is denied with `assurance_insufficient` (`403`) unless their `AssuranceLevel` meets the scope's floor:

- **`High`**: `agent:register`, `agent:delete`, `policy:write`, `fleet:create`, `fleet:manage`, `fleet:member.manage` *(local dev only: `COOP_DEV_ASSURANCE_RELAX=1` lets `SharedSecret` satisfy `High`)*
- **`Medium`**: `fleet:read`, `fleet:run.start`, `fleet:run.signal`, `fleet:run.read`
- **`Low`**: `task:create`, `task:execute`, `task:read`, `agent:read`, `agent:consult`, `tool:invoke`, `message:read`, `audit:read`

### Step 4 — Fleet Roster & Tenant Alignment (Fail-Closed)

Before dispatching `/a2a` or signaling a workflow:
1. **Fleet state**: Target fleet must exist and be `FleetStatus::Active` (`fleet_not_found` / `fleet_suspended`).
2. **Caller membership / scoped grant**:
   - Standard callers (`Operator`, etc.) must be an **active** `FleetAgent` member of the fleet.
   - `Service` principals must hold an explicit `fleet_id` grant in `coop:auth:principal:{id}:fleet_grants` (`service_without_fleet_scope_denied` otherwise).
3. **Target membership**: `target_agent` must also be an active member of the same fleet (`target_not_fleet_member` otherwise).
4. **Audit**: Every allow/deny decision is emitted to `coop:audit:events` with `principal_id`, `agent_id`, `assurance`, `identity_revision`, and `fleet_revision`.
