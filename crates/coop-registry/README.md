# `coop-registry`

Registry bounded context for Coop: backend adapter configurations, skill→HTTP route catalogs, startup route reconciliation, and skill→AuthZ scope mapping.

> [!NOTE]
> `coop-registry` holds static route catalogs and configuration structs (`AgentBackendConfig`, `SkillRoute`, `RegistryConfig`). Persistence lives in `coop-store`, and domain invariants (`Fleet`, `Scope`) live in `coop-domain`.

## Architecture

```mermaid
flowchart LR
    Callers["coop-a2a / coop-store"] -->|"AgentBackendConfig, RegistryConfig,\nfor_skill, reconcile_backends"| Lib["lib.rs\nExports + for_skill()"]
    Lib --> Backend["backend.rs\nAgentBackendConfig, SkillRoute,\nAgentBackendKind, AuthStyle, RegistryConfig"]
    Lib --> Backends["backends/\nlindle.rs · mas.rs · mcp.rs · peers.rs"]
    Lib --> Catalog["agent_catalog.rs\nreconcile_agent_routes / reconcile_backends"]
    Backend & Lib --> Domain["coop-domain\nScope, Fleet"]
```

## Modules

| File | Responsibility |
|---|---|
| `lib.rs` | Public re-exports and `for_skill()` AuthZ scope mapping |
| `backend.rs` | `AgentBackendKind`, `AuthStyle`, `SkillRoute`, `AgentBackendConfig`, and `RegistryConfig` |
| `backends/lindle.rs` | Lindle `AgentsHttp` route catalog & `agents_http_config` |
| `backends/mas.rs` | MAS FastAPI `MasHttp` routes & `mas_config` |
| `backends/mcp.rs` | MCP server factories (`mcp_config`, `mcp_config_with_auth`) |
| `backends/peers.rs` | A2A peer factory (`peer_config`) |
| `agent_catalog.rs` | Additive reconciliation of persisted `AgentsHttp` / `MasHttp` routes against code catalogs |

## Backend Kinds & Defaults

| `AgentBackendKind` | Factory | `AuthStyle` | Default Health Path | Priority |
|---|---|---|---|---|
| `Mcp` | `mcp_config` / `mcp_config_with_auth` | `McpSecret` (or `Bearer`) | `/mcp/` | `0` |
| `AgentsHttp` | `agents_http_config` | `BearerAndLindleHeader` | `/health` | `10` |
| `MasHttp` | `mas_config` | `Bearer` | `/docs` | `20` |
| `A2aPeer` | `peer_config` | `Bearer` | `/.well-known/agent.json` | `50` |

## Skill → AuthZ Scope (`for_skill`)

| Skill Pattern | `coop_domain::Scope` |
|---|---|
| `agent.register`, `agents.connect` | `Scope::AgentRegister` (`agent:register`) |
| `*.read` | `Scope::TaskRead` (`task:read`) |
| `*.consult` | `Scope::AgentConsult` (`agent:consult`) |
| `peer.message` | `Scope::ToolInvoke` (`tool:invoke`) |
| Any other skill | `Scope::TaskExecute` (`task:execute`) |

## Testing

```bash
cargo test -p coop-registry
```
