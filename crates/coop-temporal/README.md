# coop-temporal

Rust Temporal worker for Coop **ContractPipeline** (v1 = **draft stage only**).

See [docs/STRATEGY_PROCUREMENT.md](../../docs/STRATEGY_PROCUREMENT.md) · [docs/PLAN_TEMPORAL.md](../../docs/PLAN_TEMPORAL.md).

## Layout

| Module | Responsibility |
|--------|----------------|
| `config` / `coop_client` | Env + Coop HTTP |
| `fleet` / `sequence` / `gate` / `pipeline` | Domain parse / gate rules / results |
| `activities` / `workflows` | Temporal adapters |

```text
GET /fleets/{id}
  → procurement.sequence on:contract.pipeline.draft   (journey.rs hops via Coop)
  → await GateDecision (human.review_drafts) from a fleet speaker
```

Hop tables are **not** duplicated here — they live in Coop `journey.rs` / in-hub orchestrator.

## Prerequisites

- Rust (workspace edition) + **`protoc`** (`brew install protobuf`)
- Docker (for Temporal server), or Temporal CLI `temporal server start-dev`

## Quick start (full stack — preferred)

From repo root:

```bash
./scripts/up.sh           # Coop + Temporal + this worker
./scripts/demo-draft.sh   # start draft + approve gate
./scripts/down.sh
```

## Temporal-only compose

```bash
cd crates/coop-temporal
docker compose up --build -d

# from repo root
cargo run -p coop-temporal --bin coop-temporal-start -- --run-key ctr:demo-1
cargo run -p coop-temporal --bin coop-temporal-signal -- \
  --workflow-id proc:procurement:contract:ctr:demo-1 \
  --decision approve --actor agent-a --wait
```

- Temporal gRPC: `localhost:7233`
- Temporal UI: http://localhost:8088
- `COOP_DRY_RUN=1` (default) — no Lindle required

## Live Coop hops

```bash
COOP_DRY_RUN=0 COOP_BASE_URL=http://host.docker.internal:7090 docker compose up --build -d
```

Worker auth: `COOP_API_KEY` (default `gateway-service-key`).

## Local worker (server only in Docker)

```bash
docker compose up -d postgresql temporal temporal-ui
COOP_DRY_RUN=1 cargo run -p coop-temporal --bin coop-temporal-worker
```

## Bins

| Bin | Role |
|-----|------|
| `coop-temporal-worker` | Poll `procurement` queue |
| `coop-temporal-start` | Start `ContractPipeline` |
| `coop-temporal-signal` | Send `GateDecision` |

Workflow id: `proc:{fleetId}:contract:{runKey}`
