# Strategy — how Coop procurement should operate

**Audience:** product + eng  
**Job of this doc:** business operating model for the Lindle Enterprise Pilot via Coop.  
**Sub-documents (implementation detail):**

| Doc | Owns |
|-----|------|
| [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) | Pilot phases, skills, hop recipes, SP checklist |
| [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) | Durable *when* — two workflows, gates, timers |

Also: [ARCHITECTURE.md](./ARCHITECTURE.md) (hub shape) · [PLAN_LANGGRAPH.md](./PLAN_LANGGRAPH.md) (hop *how*) · [FLEET.md](./FLEET.md)

---

## Outcome (why this exists)

**Business goal:** first **~$100k documented “found money”** for a pilot customer within **~30 days**, with **Zero-Friction** rules: no re-upload, read-only sources, tenant isolation.

Coop is not the savings product. Coop is the **secure broker** that makes every automated hop attributable and gated. Lindle owns insights/contracts/persist; MAS assists debate/negotiate/risk; Temporal makes multi-day human waits safe.

```text
Found money (Lindle evidence)
        ▲
   contract action + readout
        ▲
   capability signals (investigate / correlate / decide)
        ▲
   connected tenant data (read-only)
```

If a hop does not move that chain, it does not belong in the default operating path.

---

## Operating principle

| Layer | Business question | System |
|-------|-------------------|--------|
| **What** hops run | Which skills / stages for this deal? | Coop recipes in `journey.rs` + Lindle/MAS |
| **When** they run | Survive days of waiting; who approved? | **Temporal** |
| **Who may speak / be called** | Roster for this pilot fleet | Coop **Fleet** |
| **How** a hop thinks | Draft quality, negotiate brain | **LangGraph** inside Lindle/MAS |
| **Trust** | AuthN/Z between parties | **Coop** hub |

**Rule:** do not invent a third journey. Business has **two** loops only:

1. **Capability journey** — find and rank signals (“where is the money?”)  
2. **Contract pipeline** — turn one chosen signal into a governed contract action (draft → negotiate → close)

Temporal has **exactly those two** workflow types. Stages inside the contract pipeline are phases of one deal run, not separate products.

---

## Who does what (roles)

| Actor | Business role | Day-to-day |
|-------|---------------|------------|
| **Pilot customer / buyer** | Approves drafts, terms, legal, signature | Gate decisions on Temporal runs |
| **Vendor / counterparty** | Appears on **contract** data only | Never a Fleet “side”; Lindle holds A/B |
| **Pilot operator** | Starts journeys, chases stalled gates | Starts Temporal / reviews UI |
| **Lindle** | Evidence, drafts, persist, negotiate briefing | Called via Coop `agents-http` |
| **MAS** | Vote / debate / research assist | Called via Coop `mas` |
| **Coop** | Auth + route + fleet roster + demo sequencer | Never owns RFQ/INS/contract models |
| **Temporal** | Durable deal clock + audit of gates | Worker calls Coop; not inside gateway |

---

## How a pilot week should feel

```mermaid
flowchart TB
  subgraph week [Typical pilot motion]
    A[Connect data<br/>Lindle owns connectors]
    B[Capability journey<br/>find ranked signals]
    C{Insight worth<br/>a contract action?}
    D[Contract pipeline<br/>draft → human review]
    E[Negotiate → close<br/>human terms / legal / sign]
    F[Executive readout<br/>persist found-money artifact]
  end
  A --> B --> C
  C -->|yes| D --> E --> F
  C -->|no / more signals| B
  F -. deepen .-> B
```

| Moment | Business meaning | System motion |
|--------|------------------|---------------|
| Kickoff | Principals + fleet `procurement` ready | Register adapters, keys, fleet |
| First signals | “Here are ranked opportunities” | Start **CapabilityJourney** (or demo `on: capability.journey`) |
| Contract action | “We will act on this insight” | Start **ContractPipeline** with contract/run key + data |
| Human gate | Risk / commercial control stays human | Temporal waits; speaker signals approve/reject/changes |
| Readout | CFO/sponsor sees documented savings path | MAS report assist + Lindle persist |
| Conversion | Expand scopes / longer engagement | Same hub; promote principals — not a new workflow |

**Default production path:** Temporal starts the two journeys.  
**Demo path:** same hop tables via in-hub `procurement.sequence` (no durable wait).

---

## What gets produced (artifacts)

Coop and Temporal **do not** store deal content. They produce **run identity + gate audit**. Lindle (and MAS assists) produce the business objects.

| Where | Produce (customer-visible) | Produce (system) | Do **not** produce |
|-------|----------------------------|------------------|--------------------|
| Kickoff / connect | Connected tenant coverage note | Fleet `procurement` ready; principals | Customer data copies in Coop |
| **Capability journey** | Ranked **insight list** + evidence links | Temporal run `proc:…:capability:…`; hop artifacts via Lindle/MAS | Signed contracts |
| Human picks insight | Chosen insight id + “act” decision | Handoff payload into contract run | New journey type |
| **Contract · draft** | `contractId`, request, **MSA/DPA drafts** | Gate wait `human.review_drafts` | Final signature |
| Gate: review drafts | Approve / reject / changes + comment | Temporal `GateDecision` history | — |
| **Contract · negotiate** | Terms pack + Lindle buyer briefing | Gate wait `human.approve_terms` | Legal close |
| **Contract · close** | Risk/compliance votes → legal pack | Gates legal + signature | ERP write-back |
| **Executive readout** | **Found-money dossier** (~$ documented) | Persisted Lindle artifact + optional MAS report | A third workflow |

**Pilot success package** (what the sponsor must receive by ~day 30):

1. Ranked insights (from capability)  
2. At least one **approved draft → terms → signed (or documented cutoff)** contract action  
3. A **readout** that ties insight → action → **$ found money** with evidence links  

### Ownership of each artifact

| Artifact | Owner system | Coop sees | Temporal sees |
|----------|--------------|-----------|---------------|
| Insight / investigate / correlate results | Lindle | Opaque skill result | Activity result refs |
| Vote / negotiate debate assist | MAS | Opaque skill result | Activity result refs |
| Contract request / draft / DPA bodies | Lindle Contract agent | Routed only | Activity result (`contractId`, bodies) |
| Gate decision (who/when/comment) | — | Optional forward via `fleet.signal` | **Source of truth** in history |
| Found-money readout package | Lindle persist (+ MAS report assist) | Routed only | Optional final activity |

---

## The two business loops

### 1) Capability — find the money

**Question:** What should we investigate next, and is it strong enough to act?

- Discover → analyze → decide → negotiate assist → act (often seed a contract request) → audit  
- **Must produce:** ranked insights + evidence (not a signed MSA)  
- When an insight needs a formal contract move → **hand off** to ContractPipeline (same fleet, new run key)

### 2) Contract — lock the action

**Question:** Can we produce and approve the paperwork for this pilot action?

| Stage | Business meaning | Must produce | Human gate |
|-------|------------------|--------------|------------|
| **Draft** | Request + MSA/DPA-shaped drafts from data | `contractId` + draft bodies ready to review | Review drafts |
| **Negotiate** | Commercial / terms assist (MAS + Lindle briefing) | Agreed terms pack | Approve terms |
| **Close** | Risk/compliance votes → legal → signature | Legal OK + signature record | Legal + signature |

v1 engineering ships **draft + review gate** first (see Temporal plan). Business still treats negotiate/close as the same deal — just later phases.

---

## Decision rights (gates)

Humans are not optional decoration; they are the control plane for liability.

| Gate | Who should decide | Fail closed means |
|------|-------------------|-------------------|
| Review drafts | Buyer-side commercial / ops | Reject or request changes; no negotiate |
| Approve terms | Commercial owner | No close |
| Legal approval | Legal | No signature |
| Signature | Authorized signatory | Deal incomplete |

**Operating rules:**

- Only Fleet **agents** (speakers) may signal gates — not system adapters.  
- `reject` ends the run.  
- `changes` redoes the prior machine hops, then waits again.  
- Silence past SLA → remind → escalate → timeout (Temporal timers).  
- Every decision is durable history (who / when / comment) for pilot audit.

Open product choice (tracked in TODO): which pilot phases stay **always** human vs auto-approvable later (Stage 03 autonomy). Signature stays human.

---

## Money loop (what “operating” optimizes for)

```text
1. Connect read-only sources          → trust + coverage
2. Capability journey                → candidate savings
3. Human picks 1 insight to act on   → focus
4. Contract pipeline draft + gates   → governed action
5. Persist + readout                 → documented found money
6. Repeat 2–5 inside the 30-day window
```

Success metric for the **operating system** (Coop+Temporal): time from “insight selected” to “draft ready for human” and time sitting in each gate — not hop count.

---

## What we run today vs next

| Mode | When to use | Limitation |
|------|-------------|------------|
| **Demo** `procurement.sequence` | Local / dry-run / hop debugging | Stops at gate; caller must continue; process death loses wait |
| **Temporal v1** ContractPipeline draft | Prove durable gate + Coop contact | Negotiate/close not in worker yet |
| **Temporal full** both workflows | Pilot production path | CapabilityJourney + full contract stages |

Engineering checklists live in the sub-docs. This strategy does not change when a ticket moves; it constrains *what* we build: **two loops, human gates, Coop as broker, Temporal as clock.**

---

## Non-negotiables

- No RFQ/INS/contract **payload types** in Coop  
- No third Temporal workflow “for convenience”  
- No Temporal SDK inside `coop-gateway`  
- No write-back to customer ERP/CLM in Zero-Friction pilot  
- Counterparties live on Lindle contracts, not Fleet membership  
- Hop tables stay in `journey.rs` — Temporal reuses them via Coop, does not fork them  

---

## Doc map

```text
STRATEGY_PROCUREMENT.md          ← you are here (business operate)
├── TODO_PROCUREMENT.md          ← pilot phases, skills, SP-* work
└── PLAN_TEMPORAL.md             ← durable workflows + gates
    └── crates/coop-temporal/    ← Rust worker (v1 draft)
```
