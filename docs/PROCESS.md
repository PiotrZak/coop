# Process BC — Temporal control plane

**Status:** worker + CLI outside gateway  
**BC map:** [BOUNDED_CONTEXTS.md](./BOUNDED_CONTEXTS.md)

## Rule

`coop-gateway` (**Routing**) must **not** depend on the Temporal SDK or host `/fleets/{id}/runs*` process-control APIs.

Process owns:

| Surface | Home |
|---------|------|
| Worker | `coop-temporal-worker` |
| Start workflow | `coop-temporal-start` |
| Gate signal | `coop-temporal-signal` |
| Hop recipes (*what*) | `coop-recipes` (re-exported as `coop_temporal::journey`) |

Temporal talks to the hub only over **HTTP** (`GET /fleets/{id}`, `POST /a2a` with Service key).

```mermaid
flowchart LR
  CLI[coop-temporal-start / signal] --> TC[Temporal]
  W[coop-temporal-worker] --> TC
  W -->|HTTP| GW[coop-gateway]
  CLI -.->|does not| GW
```

## Demo sequencer

In-hub `procurement.sequence` is **not** Process. Enable only with `COOP_PROCUREMENT_ORCHESTRATOR=1` (compose local demos). Prod default is off — see Terraform `procurement_orchestrator` default `0`.

## Recipes

SoT: [`crates/coop-recipes`](../crates/coop-recipes/src/lib.rs) — shared hop vocabulary.  
Process re-exports via [`journey.rs`](../crates/coop-temporal/src/journey.rs).  
Demo sequencer (`LocalOrchestrator`) depends on the same crate — no mirrored hop table.
