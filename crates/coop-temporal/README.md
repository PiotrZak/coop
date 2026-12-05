# coop-temporal

Rust Temporal worker — **ContractPipeline** v1 (draft + `GateDecision`).

Parent: [STRATEGY_PROCUREMENT.md](../../docs/STRATEGY_PROCUREMENT.md) · detail: [PLAN_TEMPORAL.md](../../docs/PLAN_TEMPORAL.md)

```bash
./scripts/up.sh
./scripts/demo-draft.sh
# UI: http://127.0.0.1:8088/namespaces/default/workflows
```

Modules: `coop` (HTTP) · `types` (DTOs) · `activities` / `workflows` (Temporal). Hop tables stay in Coop `journey.rs`.

`COOP_DRY_RUN=1` (default) plans hops only; set `0` + live Lindle to execute drafts.
