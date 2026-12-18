# Identity provisioning (subplan)

**Parent:** [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md) · **Inc 4**  
**Store layout:** [PLAN_REDIS.md](./PLAN_REDIS.md) (`coop:auth:*`)  
**PR:** Auth trust (#40)

## Goal

Operators can create principals and mint/revoke **API keys** in Redis so AuthN is not limited to hardcoded demo seed.

JWT/OIDC and mTLS stay **external** (validate + directory map only). No mint-on-connect in this increment.

## HTTP (gateway)

| Method | Path | Scope | Behavior |
|--------|------|-------|----------|
| `POST` | `/identity/principals` | `policy:write` | Create principal |
| `GET` | `/identity/principals/{id}` | `audit:read` | Fetch (no secrets) |
| `PATCH` | `/identity/principals/{id}` | `policy:write` | Update roles/status/fleet_ids; bump `identity_revision` |
| `POST` | `/identity/principals/{id}/credentials/api` | `policy:write` | Mint key — plaintext returned **once** |
| `POST` | `/identity/credentials/api/{hash}/revoke` | `policy:write` | Revoke; bump revision |

Mutations require **High** assurance (or `COOP_DEV_ASSURANCE_RELAX=1` for SharedSecret Admin demos).  
**Admin only** for mutations — Service does **not** grant `policy:write`.  
Redis required for mint/create/patch/revoke (no in-memory mint).

## Rules

- Store SHA-256 of API keys only (`hash_api_key`).
- Never log plaintext keys; GET never returns secrets.
- Any create/patch/mint/revoke → `identity_revision++`.
- Audit mutations via `authz.decision` (+ identity fields).

## Non-goals

- Mint API key on `POST /agents/connect`
- OIDC/mTLS admin bind HTTP
- Self-service signup
- Fleet CRUD ([PLAN_FLEETS.md](./PLAN_FLEETS.md))
