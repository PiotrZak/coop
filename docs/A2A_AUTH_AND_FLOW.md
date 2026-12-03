# A2A auth + gateway flow

Part of [ARCHITECTURE.md](./ARCHITECTURE.md).

1. Agent Card advertises Bearer (and optional OAuth2 / mTLS).
2. Caller sends `Authorization: Bearer …`.
3. `coop-identity` AuthN → `Principal`.
4. Domain: skill → [`Scope`](../crates/coop-domain/src/rbac.rs); role presets (Admin ≠ Act) + [`TrustScore`](../crates/coop-domain/src/trust.rs).
5. Hub routes by `target_agent` or skill priority to an `AgentBackend`.
6. Optional: `GET /fleets` — roster only; **not** used for AuthZ yet.

```text
agent --A2A message/send--> coop-gateway
                              | AuthN → TrustScore → AuthZ
                              +--> adapters (AgentsHttp / MAS / MCP / peers / sequencer)
```

Demo: `coop-demo` with `agent-a-demo-key`, skill `task.execute` (or `procurement.sequence` with a hop list).
