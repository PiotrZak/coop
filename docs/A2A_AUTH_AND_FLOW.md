# A2A auth + gateway flow

Part of [ARCHITECTURE.md](./ARCHITECTURE.md).  
**Target:** [PLAN_AUTH_TRUST.md](./PLAN_AUTH_TRUST.md) (Identity · Assurance · Authorization) · fleets: [PLAN_FLEETS.md](./PLAN_FLEETS.md)

1. Agent Card advertises Bearer (and optional OAuth2 / mTLS).
2. Caller sends `Authorization: Bearer …`.
3. `coop-identity` AuthN → `Principal` + `IdentityProof` → [`AssuranceLevel`](../crates/coop-domain/src/trust.rs) (proof only).
4. Domain: skill → [`Scope`](../crates/coop-domain/src/rbac.rs); role presets (Admin ≠ Act); permission ∧ assurance.
5. Hub: fleet membership AuthZ (co-members, or scoped Service/Admin `fleet_ids`) — see fleet plan.
6. Hub routes by `target_agent` or skill priority to an `AgentBackend`.

```text
agent --A2A message/send--> coop-gateway
                              | AuthN → identity → assurance → permission → Fleet → dispatch
                              +--> adapters (AgentsHttp / MAS / MCP / peers / sequencer)
```

Demo: `coop-demo` with `gateway-service-key`, skill `task.execute` (or `procurement.sequence` with a hop list).
