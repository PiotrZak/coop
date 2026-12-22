# coop-temporal

Rust Temporal worker — **ContractPipeline** v1 (draft + gate).

```bash
./scripts/up.sh && ./scripts/demo-draft.sh
```

Fleet/company required on start: `--fleet-id` / `--company` (workflow input). Gate ACL = fleet membership; `GATE_TIMEOUT` + `pending_gate`; stage `idempotencyKey`.

GCP: `.github/workflows/deploy.yml` (gateway + optional Temporal worker). See [OPERATIONS.md](../../docs/OPERATIONS.md).
