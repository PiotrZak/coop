# coop-temporal

Rust Temporal worker — **ContractPipeline** v1 (draft + gate).

```bash
./scripts/up.sh && ./scripts/demo-draft.sh
```

Constants in code: `COOP_FLEET_ID` / `COOP_COMPANY` (`procurement`). Gate ACL = fleet membership; `GATE_TIMEOUT` + `pending_gate`; stage `idempotencyKey`.

GCP: `.github/workflows/deploy.yml` (gateway + optional Temporal worker). See [DEPLOY.md](../../docs/DEPLOY.md).
