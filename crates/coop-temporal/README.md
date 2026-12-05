# coop-temporal

Rust Temporal worker — **ContractPipeline** v1 (draft + gate) as a DDD **Saga**.

Parent: [STRATEGY_PROCUREMENT.md](../../docs/STRATEGY_PROCUREMENT.md)

```bash
./scripts/up.sh && ./scripts/demo-draft.sh
# UI: http://127.0.0.1:8088/namespaces/default/workflows
```

| Module | Role |
|--------|------|
| `domain` | Fleet, Gate **Command**, phase **State**, gate **Strategy** |
| `saga` | Process decisions (Template Method) |
| `ports` / `adapters` | Coop port + HTTP **Adapter** |
| `activities` / `workflows` | Temporal process manager |

`COOP_DRY_RUN=1` plans hops only.