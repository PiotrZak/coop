# TODO — LangGraph (hop *how*)

**Status:** not implemented  
**Plan:** [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md)  
**Workstream index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) (workstream #3; pair with Procurement)

Temporal / `procurement-orchestrator` own *when*. LangGraph owns *how* a hop drafts or negotiates. Graphs sit behind Lindle/MAS HTTP so Coop skill names stay stable. **Zero LangGraph deps in Coop crates.**

```text
Temporal / orchestrator ──► coop-gateway (auth + route) ──► Lindle / MAS
                                                              │
                                                         LangGraph (G1–G3)
                                                              │
                                                    same skill response shape
```

| Graph | Behind | Skills (unchanged) |
|-------|--------|--------------------|
| G1 Contract draft | Lindle `ContractGrain` | `contract.draft`, `contract.dpa` |
| G2 Negotiate brief | Lindle | `lindle.negotiate` |
| G3 Risk / options | MAS | `negotiate.execute` / `vote` |

## Checklist

- [ ] L1 — G1 behind Lindle draft/dpa (ingest → band → draft → check); drafts beat pure templates on a fixed eval set
- [ ] L2 — DPA state loads MSA; mismatch → `issues[]` or failed check
- [ ] L3 — Optional clause interrupt; artifact flag for UI without breaking Coop
- [ ] L4 — G2/G3 for `lindle.negotiate` + MAS risk/compliance options
- [ ] L5 — Confirm `coop-gateway` has zero LangGraph deps; Coop docs only

## Non-goals

- No LangGraph in Coop crates
- No replacing Temporal for multi-day gates
- No new Coop skills — evolve payload only
