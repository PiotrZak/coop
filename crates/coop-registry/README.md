# `coop-registry`

Registry bounded context for Coop: backend adapter configurations, default skill→HTTP route catalogs, startup route reconciliation, and skill→AuthZ scope mapping.

> [!NOTE]
> `coop-registry` follows Open/Closed design: `AgentBackendKind` + `AgentBackendConfig::new(...)` provide per-kind defaults and builders, while `POST /agents/connect` accepts custom `routes` / `skills` / `health_path` overrides without editing Rust code. Persistence lives in `coop-store` and domain invariants (`Fleet`, `Scope`) live in `coop-domain`.

## Architecture

```mermaid
flowchart LR
    Callers["coop-a2a / coop-store"] -->|"AgentBackendConfig::new,\nRegistryConfig, for_skill,\nreconcile_backends"| Lib["lib.rs\nExports + for_skill()"]
    Lib --> Backend["backend.rs\nAgentBackendKind defaults,\nAgentBackendConfig builder,\nSkillRoute, RegistryConfig"]
    Lib --> Backends["backends/\nlindle.rs · mas.rs"]
    Lib --> Catalog["agent_catalog.rs\nreconcile_agent_routes / reconcile_backends"]
    Backend & Lib --> Domain["coop-domain\nScope, Fleet"]
```

## Modules

| File | Responsibility |
|---|---|
| `lib.rs` | Public re-exports and `for_skill()` AuthZ scope mapping |
| `backend.rs` | `AgentBackendKind` (parsing + defaults), `AgentBackendConfig` builder, `AuthStyle`, `SkillRoute`, `RegistryConfig` |
| `backends/lindle.rs` | Lindle `AgentsHttp` default route catalog (`default_agent_routes`) |
| `backends/mas.rs` | MAS FastAPI `MasHttp` default route catalog (`mas_routes`) |
| `agent_catalog.rs` | Additive reconciliation of persisted `AgentsHttp` / `MasHttp` routes against code catalogs |

## Backend Kinds & Defaults

| `AgentBackendKind` | Default `AuthStyle` | Default Health Path | Priority | Default Routes |
|---|---|---|---|---|
| `Mcp` | `McpSecret` | `/mcp/` | `0` | Discovered via `tools/list` |
| `AgentsHttp` | `BearerAndLindleHeader` | `/health` | `10` | `backends/lindle.rs` (overridable on connect) |
| `MasHttp` | `Bearer` | `/docs` | `20` | `backends/mas.rs` (overridable on connect) |
| `A2aPeer` | `Bearer` | `/.well-known/agent.json` | `50` | `peer.message` |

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
