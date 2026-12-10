# Procurement process — pain-point map by stage

**Audience:** product + eng  
**Job of this doc:** reference cycle for organising procurement problems and evidence.  
**Related:** [TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) (Coop journeys) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md) · [ARCHITECTURE.md](./ARCHITECTURE.md)

Not all software covers every stage. A Strategic Sourcing solution, for example, does not necessarily execute payments; a Procure-to-Pay platform may cover requisition, approval, purchase order, receipt, invoice, and payment.

Coop’s live journeys sit mainly on **sourcing → contract** (capability journey + contract pipeline). Stages outside that remain Lindle / ERP / finance systems — Coop only brokers A2A hops when those backends are registered.

---

## Cycle (10 stages)

| Stage | What happens | Identified pain points / evidence |
|-------|--------------|-----------------------------------|
| **1. Need identification** | Department defines what it needs to buy and the requirements. | Poorly structured requests, fragmented communication, and limited visibility. |
| **2. Requisition** | Request is formalised in the process. | Spreadsheets, email, and requests outside the workflow. |
| **3. Approval** | Managers assess need, budget, and compliance. | Delays, excessive steps, rigid workflows, and bypassing. |
| **4. Sourcing and selection** | Suppliers are searched for, assessed, and compared. | Manual search, incomplete data, and difficulty comparing proposals. |
| **5. RFQ/RFP and negotiation** | Quotations, proposals, and commercial negotiation. | Excessive email, spreadsheets, document versions, and limited bargaining power. |
| **6. Contract and purchase order** | Terms are formalised and the order is issued. | Unclear terms, contract monitoring, and unexpected costs. |
| **7. Receipt** | Delivery is checked against the order. | Delivery discrepancies and need for integration with operations. |
| **8. Supplier management** | Performance, quality, deadlines, and risks are monitored. | Inconsistent data, limited visibility, and insufficient evaluation. |
| **9. Invoice and payment** | Finance checks documents and amounts and makes payment. | Reconciliation, manual errors, approvals, and system integration. |
| **10. Analysis and improvement** | Data are used to measure performance and identify opportunities. | Limited reporting, low confidence, and difficulty detecting risks. |

```mermaid
flowchart LR
  N[1 Need] --> R[2 Requisition]
  R --> A[3 Approval]
  A --> S[4 Sourcing]
  S --> Q[5 RFQ/RFP]
  Q --> C[6 Contract / PO]
  C --> Rec[7 Receipt]
  Rec --> Sup[8 Supplier mgmt]
  Sup --> Inv[9 Invoice / pay]
  Inv --> An[10 Analysis]
  An -. improve .-> N
```

---

## Map to Coop journeys (today)

| Process stages | Coop motion | Notes |
|----------------|-------------|-------|
| 1–3 Need → Approval | Mostly out of Coop | Connectors / intake live in Lindle or ERP; Coop may route confirmations later |
| 4–5 Sourcing → RFQ/negotiate | **Capability journey** (`on: capability.journey`) | Discover / analyze / decide / negotiate hops via MAS + Lindle |
| 6 Contract (+ PO formalisation) | **Contract pipeline** (`contract.pipeline.*`) | Draft → negotiate → close with human gates |
| 7–9 Receipt → Payment | Out of Zero-Friction pilot | No ERP write-back; Invoice agent is follow-on after Contract is real |
| 10 Analysis | Pilot readout + Lindle persist | MAS report assist; found-money dossier |

```text
Need → Requisition → Approval     (upstream / ERP)
        ↓
Sourcing → RFQ/RFP → Negotiate    ← capability.journey
        ↓
Contract / PO                     ← contract.pipeline
        ↓
Receipt → Supplier → Invoice/Pay  (downstream / finance)
        ↓
Analysis & improvement            ← readout / persist
```

**Rule:** this map organises *problems*. Durable deal runs stay Capability + Contract ([TODO_PROCUREMENT.md](./TODO_PROCUREMENT.md) / [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md)). Intake before the pilot is Coop Temporal **PrePilotAnalysis** ([PLAN_PREPILOT.md](./PLAN_PREPILOT.md)); question bank + fit conclusion live in [Lindle PLAN_PREPILOT](../../Lindle/docs/plan(todo)/PLAN_PREPILOT.md).
