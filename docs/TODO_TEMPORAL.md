# TODO — Temporal (durable *when*)

**Status:** v1 scaffold (`crates/coop-temporal/`); draft+gate partial  
**Plan:** [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · pre-pilot: [PLAN_PREPILOT.md](./PLAN_PREPILOT.md) · −1→0 onboarding: [PLAN_ONBOARDING.md](./PLAN_ONBOARDING.md)  
**Workstream index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) (workstream #2; pair with Hub)

Temporal owns durable waits, gates, retries, timers. Coop stays auth + route. In-hub `procurement.sequence` = demo/dry_run only in prod. Pre-pilot intake lives in this workstream.

## Diagram

```mermaid
flowchart TB
  TC[Temporal Cloud ContractPipeline] --> W[coop-temporal worker]
  W --> GW[coop-gateway /a2a]
  GW --> UP[Lindle / MAS]
  W --> G[Human gate signal]
  G -.-> TC
  TC --> PP[PrePilot planned]
```

| Workflow | Journey | Status |
|----------|---------|--------|
| **ContractPipeline** | draft → negotiate → close | Draft stage scaffold; live Lindle + later phases TODO |
| **CapabilityJourney** | discover → … → audit | After ContractPipeline draft works |
| **PrePilotAnalysis** | ask → collect → synthesize → review | Planned MVP; child→TenantOnboarding ([PLAN_ONBOARDING](./PLAN_ONBOARDING.md)) |
| **TenantOnboarding** | provision → review tenant | Planned MVP; also standalone for −1a |

## Checklist

- [x] T1 — Compose: Temporal + UI + DB + worker; start ContractPipeline
- [ ] T2 — Draft-stage activities (hops 1–3) via Coop `/a2a` (dry-run done; live Lindle TODO)
- [x] T3 — Gate `human.review_drafts`; reject / changes / approve (`GateDecision` signal; restart mid-wait TODO)
- [x] T4 — Remind / escalate / timeout on that gate
- [x] T5 — Fleet Temporal HTTP: `POST/GET /fleets/{id}/runs…` (start/signal/status) for PrePilot + Onboarding + Contract
- [ ] Mark in-hub `procurement.sequence` as demo/dev only; Temporal = prod waits
- [ ] Negotiate + close phases in the same ContractPipeline workflow
- [ ] CapabilityJourney as workflow #2
- [x] PrePilotAnalysis + TenantOnboarding (child handoff, seed tiers) — [PLAN_ONBOARDING.md](./PLAN_ONBOARDING.md) · [PLAN_PREPILOT.md](./PLAN_PREPILOT.md)
- [x] Worker + start/signal + gateway clients: `TEMPORAL_API_KEY` (+ TLS) for Temporal Cloud
- [ ] Prod worker → Temporal Cloud (ops cutover lives in [TODO_DEVOPS.md](./TODO_DEVOPS.md) · [DEPLOY.md](./DEPLOY.md#temporal-cloud-once))

## Non-goals (v1)

- No Temporal SDK inside hop / sequence logic (`coop-gateway` may hold a **start/signal client** for T5 / onboarding MVP — see [PLAN_ONBOARDING.md](./PLAN_ONBOARDING.md))
- No separate workflow per `contract.pipeline.*` `on` event
- No CapabilityJourney until ContractPipeline draft works
