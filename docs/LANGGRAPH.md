# LangGraph Implementation & HITL Integration

> **Rule:** **LangGraph is integrated within the Rust Coop crates.** LangGraph execution lives inside Rust Coop (e.g. a `coop-langgraph` crate / `coop-a2a` integration calling Lindle/Neo4j and MAS backends), while **Temporal** (`coop-temporal`) owns all durable waits, timers, and human `GateDecision` phase gates.

---

## 1. Architecture & Responsibility Split

| Layer | Owner | Responsibility |
| --- | --- | --- |
| **Auth Hub & Routing** | `coop-gateway` (`coop-a2a`) | AuthN (mTLS / JWT / API key), RBAC (`Scope`), fleet membership, tenant alignment, secret injection, and Langfuse OTEL spans. |
| **Durable Orchestration & HITL** | `coop-temporal` | Workflow state, retries, `GATE_TIMEOUT` timers, `wait_condition`, `GateDecision` / `AnswerBatch` signals, and child-workflow handoffs. |
| **In-Hop Reasoning** | **LangGraph** (Coop crates) | Multi-step LLM drafting, consistency checks, and negotiation reasoning behind Coop skills (calling Lindle/Neo4j or MAS as needed). Never holds durable HITL waits. |

---

## 2. How LangGraph Connects to `ContractPipeline` & `GateDecision`

```mermaid
sequenceDiagram
    participant Caller as Caller / UI
    participant Coop as coop-gateway
    participant Graph as Rust Coop LangGraph (G1)
    participant Temp as Temporal (ContractPipeline)

    Caller->>Coop: POST /fleets/{id}/runs (ContractPipeline)
    Coop->>Temp: start_workflow(ContractPipeline)
    Temp->>Coop: POST /a2a (contract.draft)
    Coop->>Graph: Run LangGraph G1 (X-Tenant-ID)
    Note over Graph: ingest -> band -> templates -> draft -> check
    Graph-->>Temp: draft + optional status=needs_clause_review
    Note over Temp: Suspends at human.review_drafts (GATE_TIMEOUT)
    Caller->>Coop: POST /fleets/{id}/runs/{wf}/signal (GateDecision)
    Coop->>Temp: signal GateDecision(approve | reject | changes)
    alt decision == changes (1 redo allowed)
        Temp->>Coop: POST /a2a (contract.draft + review_comment)
        Coop->>Graph: Re-run G1 with review_comment
        Temp-->>Temp: Return to human.review_drafts gate
    else decision == approve / reject
        Temp-->>Caller: Complete or Reject
    end
```

### Why LangGraph Interrupts Feed Temporal Gates
1. **Stateless in-hop execution in Rust Coop**: If G1 triggers an optional `clause_interrupt`, the Rust Coop LangGraph runner returns `status: "needs_clause_review"` with the drafted clauses and flagged mismatches.
2. **Temporal owns the wait**: `ContractPipeline` (`crates/coop-temporal/src/workflows.rs`) suspends durably at `pending_gate = "human.review_drafts"` via `ctx.wait_condition(|s| s.gate.is_some())` with `GATE_TIMEOUT`.
3. **Coop gates the human signal**: `POST /fleets/{id}/runs/{workflow_id}/signal` (`fleet_signal` in `crates/coop-a2a/src/temporal_fleet.rs`) enforces `Scope::FleetRunSignal`, fleet membership, and `bind_signal_actor` (`actor == caller` unless scoped Service/Admin).
4. **One redo on `changes`**: `GateDecisionKind::strategy()` (`crates/coop-temporal/src/domain.rs`) maps:
   - `approve` → `GateStrategy::Complete`
   - `reject` → `GateStrategy::Reject`
   - `changes` → `GateStrategy::RedoDraft { comment }` — re-runs `run_sequence_stage` once with `review_comment`, then waits again at `human.review_drafts`.

---

## 3. Graph Specifications (L1–L4)

### G1 — Contract & DPA Drafting (Rust Coop: `contract.draft` / `contract.dpa`)
- **Nodes**: `ingest_data_package` → `resolve_volume_band` → `select_clause_templates` → `draft_sections` → `consistency_check` → optional `clause_interrupt`.
- **DPA requirement (L2)**: When `skill == "contract.dpa"`, `ingest_data_package` loads the prior MSA from Lindle/Neo4j and flags volume, tier, or category mismatches.
- **Interrupt contract (L3)**: When `consistency_check` or policy rules require human review, return:
  ```json
  {
    "status": "needs_clause_review",
    "draft": { "sections": [...] },
    "mismatches": ["volume_band_drift"],
    "review_prompt": "Verify liability cap against prior MSA"
  }
  ```
- **Fallback**: Deterministic clause templates remain the fallback when LangGraph is disabled or dry-run.

### G2 — Negotiate Brief (Rust Coop: `lindle.negotiate`)
- Reads contract draft, counterparty history (from Lindle/Neo4j), and prior `review_comment` to produce negotiation term packs for `contract.pipeline.negotiate`.

### G3 — Risk & Compliance Options (Rust Coop: `negotiate.execute` / `vote`)
- Evaluates risk/compliance options and candidate counter-proposals, calling MAS HTTP routes (`crates/coop-registry/src/backends/mas.rs`) where needed.

---

## 4. Other Temporal HITL Touchpoints

| Workflow | Reasoning Hop | Temporal Gate | Signal(s) |
| --- | --- | --- | --- |
| `PrePilotAnalysis` | `prepilot.synthesize` (Lindle/MAS) | `prepilot.review` | `AnswerBatch`, `GateDecision` |
| `TenantOnboarding` | `onboarding.provision` (Lindle) | `onboard.review_tenant` | `GateDecision` |
| `ContractPipeline` | `contract.draft` (Rust Coop G1) | `human.review_drafts` | `GateDecision` |

---

## 5. Approver Identity & `GateDecision` Signal Contract (HTTP → Temporal)

**The person allowing/signaling a LangGraph HITL gate must have a verified Coop identity:**
1. **Registered active `Principal`**: The approver authenticates via Coop AuthN (OIDC/OAuth2 JWT, mTLS, or API key) and resolves to an active `Principal` in `coop-store` / `coop-identity` (`PrincipalStatus::Active`).
2. **Minimum assurance (`Medium`) & RBAC scope**: `POST /fleets/{id}/runs/{workflow_id}/signal` requires `Scope::FleetRunSignal` (`fleet:run.signal`) with `AssuranceLevel::Medium` ([trust.rs](file:///Users/piotr/Documents/GitHub/coop/crates/coop-domain/src/trust.rs)) — OIDC/OAuth2 JWT or mTLS in production (`SharedSecret` only passes locally with `COOP_DEV_ASSURANCE_RELAX=1`).
3. **Fleet membership & actor binding (`bind_signal_actor`)**: The approver must be an active member of `{id}` (`hub.check_fleet_member`), have a canonical `mapped_agent_id()` (`identity_mapping_missing` if unbound), and `body.actor` must equal their verified `agent_id` (unless a scoped `Service`/`Admin` holds an explicit `fleet_ids` grant for `{id}`).
4. **Audited decision**: Coop records `fleet.run.scope` and `fleet.run` audit events with `principal_id`, `agent_id`, `identity_revision`, and `fleet_revision`.

```bash
curl -sS -X POST "$COOP_URL/fleets/procurement/runs/$WORKFLOW_ID/signal" \
  -H "Authorization: Bearer $APPROVER_JWT_OR_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "signal": "GateDecision",
    "gate_id": "human.review_drafts",
    "actor": "approver-agent-id",
    "decision": "changes",
    "comment": "Align liability cap with prior MSA section 8.2"
  }'
```

- `decision`: `approve` | `reject` | `changes` (parsed by `parse_decision` in `crates/coop-a2a/src/temporal_fleet.rs`).
- `gate_id`: defaults by workflow (`human.review_drafts`, `prepilot.review`, `onboard.review_tenant`).

---

## 6. Verification Checklist (L1–L5)
- [ ] **L1**: `contract.draft` / `contract.dpa` runs G1 behind Lindle HTTP with template fallback.
- [ ] **L2**: `contract.dpa` loads prior MSA and surfaces mismatches in output.
- [ ] **L3**: `needs_clause_review` output hands off to `ContractPipeline` `human.review_drafts` gate; `GateDecision(changes)` re-runs G1 with `review_comment`.
- [ ] **L4**: `lindle.negotiate` (G2) and MAS `negotiate.execute` / `vote` (G3) wired behind existing skills.
- [ ] **L5**: LangGraph is integrated in the Coop crates while `coop-temporal` retains all durable waits, timers, and `GateDecision` phase gates.
