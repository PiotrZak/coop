# `coop-registry`

Registry bounded context for Coop: backend adapter configs, skill→route factories, catalog reconciliation, and skill→AuthZ scope mapping.

## Architecture

```mermaid
flowchart LR
    Callers["coop-a2a / coop-store"] -->|"AgentBackendConfig, RegistryConfig,\nfor_skill, reconcile_backends"| Lib["lib.rs"]
    Lib --> Backend["backend.rs\nAgentBackendConfig, SkillRoute,\nAgentBackendKind, AuthStyle, RegistryConfig"]
    Lib --> Backends["backends.rs\nLindle AgentsHttp, MCP,\nMAS, A2A peer factories"]
    Lib --> Catalog["agent_catalog.rs\nreconcile_agent_routes / reconcile_backends"]
    Lib --> Domain["coop-domain\nScope, Fleet"]
```

## Modules

| File | Responsibility |
|---|---|
| `lib.rs` | Public re-exports and `for_skill()` AuthZ scope mapping (`agent.register`, `*.read`, `*.consult`, `peer.message`, `task:execute`) |
| `backend.rs` | `AgentBackendKind`, `AuthStyle`, `SkillRoute`, `AgentBackendConfig`, and `RegistryConfig` |
| `backends.rs` | Backend factories (`agents_http_config`, `default_agent_routes`, `mcp_config`, `mcp_config_with_auth`, `mas_config`, `peer_config`) |
| `agent_catalog.rs` | Additive reconciliation of persisted `AgentsHttp` / `MasHttp` routes against code catalogs |

## Testing

```bash
cargo test -p coop-registry
```
