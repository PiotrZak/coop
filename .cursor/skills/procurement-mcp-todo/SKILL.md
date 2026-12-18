---
name: procurement-mcp-todo
description: >-
  Drive the procurement fleet that pulls tenant data via Lindle MCP and pushes
  that context into other MCPs (Pipeworx OCDS, Kendrickjr, Zavora). Use when the
  user mentions procurement fleet, Lindle MCP → other MCPs, Pipeworx, OCDS,
  oc_coverage, Kendrickjr, Zavora, mcp-procurement, stdio bridge, or this todo.
disable-model-invocation: true
---

# Procurement MCP TODO

## Core idea

One fleet **`procurement`**. Orchestrator pulls **from Lindle MCP** (tenant SoT), then **pushes** that context into sibling MCPs. External MCPs never own Lindle tenants; they consume a compact briefing derived from Lindle tools.

```text
Caller / Temporal
       │  procurement.sequence  (or explicit sequence[])
       ▼
┌──────────────── procurement fleet ────────────────┐
│  procurement-orchestrator                         │
│       │                                           │
│       ├─1─ READ  → mcp-lindle   (X-Tenant-ID)     │
│       │         suppliers · contracts · invoices  │
│       │         renewals · concentration · risk   │
│       │                                           │
│       ├─2─ PUSH  → pipeworx     OCDS match/search │
│       ├─3─ PUSH  → kendrickjr   policy/RFQ/spend  │
│       └─4─ PUSH  → zavora       PO/RFQ sandbox    │
│                                                   │
│  (+ agents-http / mas when journey needs Orleans) │
└───────────────────────────────────────────────────┘
```

**Push** = next hop `data` carries selected fields from prior hop artifacts (opaque JSON). Coop does not transform domain types — sequencer/Temporal only forwards `message.data` / per-hop overrides. Prefer a small **briefing** object (tenant id, top suppliers, renewals window, spend hints) over dumping full graph payloads.

### Not a new Temporal workflow

Coop keeps **two** procurement Temporal workflows only ([PLAN_TEMPORAL](../../../docs/PLAN_TEMPORAL.md)):

| Workflow | Role |
|----------|------|
| **CapabilityJourney** | First signals — **home for Lindle MCP pull → sink MCP push** (Discover/Analyze hops or `sequence[]` inject) |
| **ContractPipeline** | Draft → negotiate → close — optional later sink hops for OCDS/context; not the primary pipe |

Do **not** add `McpPipeWorkflow` / third choreography. Demo path: in-hub `procurement.sequence` + same hop table; Temporal owns durable *when* when CapabilityJourney ships.

## Fleet roster (system members)

| Agent id | Kind | Role in pipe |
|----------|------|----------------|
| `procurement-orchestrator` | in-hub / Temporal | Runs sequence: read Lindle → push others |
| `mcp-lindle` | MCP HTTP | **Source** — tenant Neo4j tools |
| `pipeworx` | MCP HTTP | **Sink** — live OCDS (~1.4M) |
| `kendrickjr` | MCP via **HTTP bridge** | **Sink** — policy/RFQ/budget/risk (Postgres) |
| `zavora` | MCP via **HTTP bridge** | **Sink** — in-memory PO/RFQ sandbox |
| `agents-http` | optional | Orleans investigate/correlate/contract |
| `mas` | optional | Debate / vote / report |

Principals (`operator` / Service) AuthN separately; membership / fleet scope gates dispatch.

## MCP inventory

| Id | Transport | Data | Connect |
|----|-----------|------|---------|
| **mcp-lindle** | `{LINDLE}/mcp` | Tenant graph | Direct + `X-Tenant-ID` |
| **pipeworx** | `https://gateway.pipeworx.io/open-contracting/mcp` | Live OCDS | Direct (anonymous OK; optional Bearer) |
| **kendrickjr** | stdio → bridge | DB/RAG (demo unless loaded) | Bridge URL then connect |
| **zavora** | stdio → bridge | Empty HashMap until tools write | Bridge URL then connect |

Docs: [FLEET](../../../docs/FLEET.md) · [ORCHESTRATOR](../../../docs/ORCHESTRATOR.md) · [TODO_PROCUREMENT](../../../docs/TODO_PROCUREMENT.md) · Lindle [MCP_TOOL_HOST](../../../../Lindle/ProcureIQ/docs/MCP_TOOL_HOST.md)

## When invoked

1. Ask once if missing: **tenantId** · **which sinks** (pipeworx / kendrickjr / zavora) · **env**.
2. Checklist → TodoWrite; order: fleet → Lindle read → Pipeworx push → bridges for stdio sinks.
3. Connect-first Redis; nested skills `coop:agent:{id}:skills`.
4. Opaque hops only. Three tenant notions stay distinct (`principal` · fleet label · Lindle `tenantId`).

## Sequence pattern (read → push)

Default shape for `procurement.sequence` / Temporal hops:

| Step | `target_agent` | Skill (examples) | `data` |
|------|----------------|------------------|--------|
| 1a | `mcp-lindle` | `list-all-suppliers` / `top-risk-suppliers` | `{ tenant_id }` |
| 1b | `mcp-lindle` | `renewal-impact-analysis` | `{ tenant_id, days_ahead }` |
| 1c | `mcp-lindle` | `supplier-concentration-analysis` | `{ tenant_id }` |
| 2 | `pipeworx` | `oc_tender_search` / `oc_coverage` | briefing: supplier names, countries, categories from step 1 |
| 3 | `kendrickjr` | policy / RFQ / spend tools | briefing + optional OCDS hits |
| 4 | `zavora` | create/match supplier·PO·RFQ tools | briefing only (sandbox — **not** Lindle write-back) |

Inject via:

```json
{
  "on": "capability.journey",
  "sequence": [
    {"id":"pull.suppliers","target_agent":"mcp-lindle","skill":"list-all-suppliers"},
    {"id":"pull.renewals","target_agent":"mcp-lindle","skill":"renewal-impact-analysis"},
    {"id":"push.ocds","target_agent":"pipeworx","skill":"oc_tender_search"},
    {"id":"push.policy","target_agent":"kendrickjr","skill":"<from tools/list>"},
    {"id":"push.sandbox","target_agent":"zavora","skill":"<from tools/list>"}
  ],
  "data": { "tenant_id": "<LINDLE_TENANT>" }
}
```

Until hop-result stitching exists in the sequencer, agent/operator may pass `steps.{id}.data` overrides from prior artifacts — note as hub gap if missing.

## Checklist

### A — Fleet

- [ ] Create/ensure fleet `procurement`
- [ ] Connect/join all system members above (sinks only when ready)
- [ ] Orchestrator demo (`COOP_PROCUREMENT_ORCHESTRATOR=1`) with `on: capability.journey` + MCP `sequence[]` — **or** same hops on Temporal CapabilityJourney (no third workflow)
- [ ] AuthZ: caller co-member; systems are invoke targets only

### B — Source: Lindle MCP

- [ ] Connect `mcp-lindle` → Lindle `/mcp` with graph skills
- [ ] Smoke read with real `tenant_id` (`list-all-suppliers` or `renewal-impact-analysis`)
- [ ] Confirm fail-closed without/wrong `X-Tenant-ID`

Lindle tools: `supplier-lookup` · `vendor-risk-analysis` · `renewal-impact-analysis` · `contract-dependency-lookup` · `top-risk-suppliers` · `obligation-status-check` · `supplier-concentration-analysis` · `list-all-suppliers` · `list-all-contracts` · `list-all-invoices`

### C — Sink: Pipeworx (first push target)

- [ ] Connect `pipeworx` → `https://gateway.pipeworx.io/open-contracting/mcp`
- [ ] Skills: `oc_coverage` · `oc_tender_search` · `oc_recent` · `oc_process_history`
- [ ] Smoke `oc_coverage` alone, then **push** search args derived from Lindle supplier/renewal briefing
- [ ] Optional anonymous; API key if rate-limited
- [ ] `X-Tenant-ID` from Coop is ignored by Pipeworx — OK

### D — Sinks: Kendrickjr + Zavora (stdio bridge)

- [ ] Stdio → Streamable-HTTP bridge (shared secret Coop understands)
- [ ] Bridge + connect `kendrickjr` — policy/RFQ/budget/risk/spend tools
- [ ] Bridge + connect `zavora` — 37 supplier/PO/RFQ/contract tools
- [ ] Seed data (Zavora empty until writes; Kendrickjr demo DB)
- [ ] Push hops only **after** Lindle read; never treat Zavora writes as Lindle SoT

Bridge non-goals v0: no in-gateway stdio; no Coop-owned Postgres for these apps.

### E — End-to-end pipe

- [ ] Sequence runs: Lindle pull → ≥1 sink push for named tenant
- [ ] Briefing fields documented (what we forward)
- [ ] Hop stitching: automatic **or** manual `steps.*.data` with gap filed
- [ ] No secrets in artifacts; no cross-tenant Lindle reads

### F — Done when

- [ ] Fleet `procurement` lists `mcp-lindle` + at least `pipeworx`
- [ ] One full **read → push** demo (Lindle → Pipeworx) via orchestrator or explicit sequence
- [ ] Stdio sinks: connected behind bridge **or** deferred explicitly
- [ ] Gaps → `docs/TODO_PROCUREMENT.md` / `TODO_PLATFORM.md` (esp. artifact→next-hop data)

## Rules

- **Direction:** Lindle MCP = pull source; Pipeworx/Kendrickjr/Zavora = push sinks.
- One connect body per host; skills = tool names; unique agent ids.
- Zavora/Kendrickjr output does **not** write back to Lindle unless a separate Lindle agents-http hop is added on purpose.
- Prefer Temporal for durable waits; in-hub sequencer demo-only in prod.
- Do not replace Lindle deal SoT with Zavora’s HashMap.

## Shipped in Coop (this branch)

- [x] `capability.journey` prepends `0.pull.*` → `0.push.ocds` (`coop-recipes`)
- [x] Sequencer forwards `prior_hops` (default on; `forward_prior: false` to disable)
- [x] Connect: empty MCP `auth_secret` OK; default skills for `mcp-lindle` / `pipeworx`
- [x] Docs: TODO_PROCUREMENT · ENV · FLEET · ORCHESTRATOR · PLAN_TEMPORAL
- [ ] Live connect + smoke against real Lindle `/mcp` + Pipeworx (ops)
- [ ] Stdio bridges for Kendrickjr / Zavora

## Progress format

```text
Fleet procurement: …
B Lindle pull: …
C Pipeworx push: …
D Bridge / Kendrickjr / Zavora: …
Read→push demo: …
Blockers: …
Next: …
```
