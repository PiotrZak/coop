# TODO — Stack Overflow MCP as Coop A2A adapter

**Track checklist in:** [TODO_PLATFORM.md](./TODO_PLATFORM.md) (workstream #6)

**Status:** not implemented  
**Upstream:** [Stack Overflow MCP](https://api.stackexchange.com/docs/mcp-server) (`mcp.stackoverflow.com`)  
**Related:** [PLAN_EXA.md](./PLAN_EXA.md) · MCP connector [`connectors/mcp`](../crates/coop-a2a/src/connectors/mcp/) · [REDIS_IRIS.md](./REDIS_IRIS.md)

## Goal

Expose Stack Overflow knowledge (`so_search`, `get_content`) as a Coop `system` agent via `POST /a2a` (`target_agent` + skill = tool name), same pattern as Lindle MCP / Exa.

## Blocker today

Coop MCP connect assumes **shared secret** (`X-MCP-Secret` / Bearer = `auth_secret`). Stack Overflow MCP uses **Stack Exchange OAuth** via `npx mcp-remote mcp.stackoverflow.com` (interactive login). Rate limit: **100 calls/day** per authenticated user (contact sales for more).

## Options

| Approach | Work | Notes |
|----------|------|--------|
| **A. OAuth-holding proxy** | Small sidecar: complete OAuth once, expose Streamable HTTP `/mcp/` with Coop-compatible secret | Fastest path; fits current `McpClient` + `/agents/connect` |
| **B. Extend Coop MCP auth** | Support OAuth access token (and refresh) on MCP connector / connect body | Cleaner long-term; more code in hub |
| **C. IDE-only** | Use SO MCP in Cursor; no A2A | Out of scope for this TODO |

Prefer **A** for a spike; **B** if multiple OAuth MCPs appear (SO, others).

## Tools → skills

| MCP tool | Coop `skill` | Typical `message.data` |
|----------|--------------|-------------------------|
| `so_search` | `so_search` | search query params per SO MCP docs |
| `get_content` | `get_content` | ids for questions / answers / comments |

Register via connect e.g. `id: "stackoverflow"`, `fleet_id` optional, `skills: ["so_search","get_content"]`.

## Checklist

- [ ] Spike: call SO MCP tools with a obtained OAuth token (confirm Streamable HTTP URL + headers)
- [ ] Choose A (proxy) vs B (native OAuth on `McpClient`)
- [ ] If A: deploy/local proxy + `POST /agents/connect` curl recipe in README / ENV
- [ ] If B: `AuthStyle` / connect fields for OAuth; store refresh encrypted in Redis (like agent secrets)
- [ ] Do **not** send `X-Tenant-ID` unless SO requires it (Lindle-specific); make tenant header optional on MCP connector
- [ ] Document attribution (SO content CC BY-SA) and 100/day limit
- [ ] Optional: fleet membership + AuthZ for who may call `stackoverflow`
- [ ] Tests: mock tools/call; no live OAuth in CI

## Non-goals (v0)

- Replacing Lindle graph tools
- Bypassing Coop AuthN (caller still uses Coop API keys)
- Exceeding SO free tier without sales agreement
