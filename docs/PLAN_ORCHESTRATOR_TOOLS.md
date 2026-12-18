# Procurement orchestrator — common truth + implementation plan

**This is the single source of truth** for journeys, MCP response handling, and tool/orchestrator fixes.  
Older notes redirect here: [TODO_ORCHESTRATOR_IMPROVEMENTS](./TODO_ORCHESTRATOR_IMPROVEMENTS.md) · [TODO_JOURNEY_IMPROVEMENTS](./TODO_JOURNEY_IMPROVEMENTS.md).

**Scope:** Coop `procurement.sequence` + tools (`mcp-lindle`, `pipeworx`, `mcp-enterprise-proc`, `mcp-zavora-*`).  
**Out of scope except detection:** messy titles, missing supplier links, risk=1.0 — Lindle owns fixes; Coop may flag.  
**Evidence:** tenant `synthapse` · Redis `coop:result:synth2-*`.

### Links

| What | URL |
|------|-----|
| Interactive SSOT canvas | Open beside chat: `orchestrator-tools-ssot.canvas.tsx` (Cursor canvases) |
| Plan on GitHub | [PLAN_ORCHESTRATOR_TOOLS.md](https://github.com/PiotrZak/coop/blob/feat/mcp-procurement-connect/docs/PLAN_ORCHESTRATOR_TOOLS.md) |
| README tools / scenarios | [README.md](https://github.com/PiotrZak/coop/blob/feat/mcp-procurement-connect/README.md) |
| Issues #46–#61 | [range](https://github.com/PiotrZak/coop/issues/46) · [open P0](https://github.com/PiotrZak/coop/issues?q=is%3Aissue+is%3Aopen+label%3AP0) · [orchestrator](https://github.com/PiotrZak/coop/issues?q=is%3Aissue+label%3Aorchestrator) |
| #46 Failed hops as ok | https://github.com/PiotrZak/coop/issues/46 |
| #47 Arg mapping | https://github.com/PiotrZak/coop/issues/47 |
| #48 Foreach fan-out | https://github.com/PiotrZak/coop/issues/48 |
| #49 Write skill gate | https://github.com/PiotrZak/coop/issues/49 |
| #50 Trust tenant align | https://github.com/PiotrZak/coop/issues/50 |
| #51 List cap / cursor | https://github.com/PiotrZak/coop/issues/51 |
| #52 Risk score 1.0 | https://github.com/PiotrZak/coop/issues/52 |
| #53 Supplier master links | https://github.com/PiotrZak/coop/issues/53 |
| #54 Mixed currency | https://github.com/PiotrZak/coop/issues/54 |
| #55 Stale statuses | https://github.com/PiotrZak/coop/issues/55 |
| #56 Obligations none-due | https://github.com/PiotrZak/coop/issues/56 |
| #57 Stub honesty | https://github.com/PiotrZak/coop/issues/57 |
| #58 OCDS from tenant | https://github.com/PiotrZak/coop/issues/58 |
| #59 Scenarios / hop IDs | https://github.com/PiotrZak/coop/issues/59 |
| #60 Personal-data class | https://github.com/PiotrZak/coop/issues/60 |
| #61 Run quality report | https://github.com/PiotrZak/coop/issues/61 |

---

## Common truth (MCP responses)

| Question | Answer today |
|----------|----------------|
| Are **errors** handled? | **Yes.** MCP `isError: true` → hop `status: error` + message; run `ok: false` / `partial` + `failed_hops`. |
| Are **stubs** handled? | **Detected only.** `quality: stubbed`, but hop stays `status: ok` → run can look successful (`conc`/`audit`). |
| Are **payloads** normalized across MCPs? | **No.** Foreach peels Lindle `content[].text` JSON; no shared hop `data` / briefing for Pipeworx or enterprise. |
| Do later hops use earlier results? | **Weakly.** `prior_hops` metadata only; OCDS still uses shared `query` (`it` / `procurement`). |
| Are **writes** safe? | **Gated.** `generate_rfq` / `rfq_create` → `blocked_write` unless `dry_run` or `allow_writes` (shows as partial today). |
| Tenant on trust? | **Partial.** When principal is `shared`, `coop_trust.tenant_id` = message tenant (`synthapse`); still low shared_secret. |

```text
mcp-lindle      → real JSON (or isError)     → handled; foreach works
pipeworx        → real OCDS                 → args mapped; results unused downstream
enterprise/zavora mocks → ok:server:tool    → stubbed quality, status still ok  ← honesty gap
```

### Shipped in Coop (keep)

- [x] `isError` → hop error; `failed_hops` / `partial`
- [x] Per-skill arg allowlists (`skill_meta`); required args fail before call
- [x] `foreach` + cap 10 (vendor risk, contract deps)
- [x] Write skill gate → hop `awaiting_human` (stops run; not `partial` from blocks)
- [x] Run `quality` counters + `fully_real` / `summary`
- [x] Trust prefers `data_tenant_id` when principal is `shared`
- [x] Stub ⇒ `status: stubbed` (never `ok`); `allow_stubs` (default true)
- [x] Run `state` + A2A Task status (`completed` / `completed_with_warnings` / `partial`→Failed / `awaiting_human`→InputRequired)
- [x] Foreach circuit breaker (2 identical errors → skip rest)

### Not yet true (work below)

- [ ] Normalized hop envelope + briefing → OCDS/enterprise
- [ ] Lindle: VendorRiskProfile JSON, pagination, currency totals, obligations
- [ ] Write phase: single-use `approval_token` + proposal hash (gate already → `awaiting_human`)

### Code map (names in this repo)

| Plan name | Real location |
|-----------|----------------|
| Orchestrator | [`crates/coop-a2a/src/adapters/demo/procurement/mod.rs`](../crates/coop-a2a/src/adapters/demo/procurement/mod.rs) |
| Journeys / foreach / write tags | [`crates/coop-recipes/src/lib.rs`](../crates/coop-recipes/src/lib.rs) + [`skill_meta.rs`](../crates/coop-recipes/src/skill_meta.rs) |
| MCP adapter | [`crates/coop-a2a/src/adapters/mcp/mod.rs`](../crates/coop-a2a/src/adapters/mcp/mod.rs) |
| Trust / tenant gate | [`crates/coop-a2a/src/hub.rs`](../crates/coop-a2a/src/hub.rs) (`check_tenant_alignment`, `attach_trust`) |
| Stub bridges | [`scripts/mock_mcp_http.py`](../scripts/mock_mcp_http.py) + compose profile |
| Lindle tools (Python) | Lindle MCP host — **not in this repo**; `VendorRiskProfile` error is theirs |

---

## 1. Defects + synthapse evidence

| # | Defect | Evidence (synth2) | Pri | Owner |
|---|--------|-------------------|-----|--------|
| 1 | `vendor-risk-analysis` crashes | `synth2-risk`: foreach×5 all `isError` — `VendorRiskProfile is not JSON serializable` | P0 | **Lindle** |
| 2 | Stubbed hops `status: ok` | enterprise/Zavora: `quality: stubbed`, status still `ok` (e.g. conc 3 stubs, audit 4) | P0 | **Coop** + mock |
| 3 | Outer Task `completed` when `ok: false` | Hub Task always `completed_task`; Redis status now `partial`/`error` for sequence, but A2A Task status still looks “done” | P0 | **Coop** |
| 4 | Tenant / assurance | `coop_trust.tenant_id=synthapse` via data tenant when principal `shared`; still `assurance: low`, `proof: shared_secret` | P0 | **Coop** Identity |
| 5 | `list-all-*` capped at 5 | contracts/invoices/suppliers pages size 5; deps foreach only 5 | P1 | **Lindle** (+ Coop pager) |
| 6 | Deps miss contracts outside page | Decathlon in renewals/risk, not always in first list page | P1 | **Lindle** + Coop union-IDs |
| 7 | Mixed-currency sum | renewal text: `total value: 16580.00` with currencies `{USD, PLN}` | P1 | **Lindle** |
| 8 | Expired-but-active | NDA etc. past `end_date`, status still in progress (earlier runs) | P1 | **Lindle** |
| 9 | Obligation false negatives | “No overdue…” while pending/ended exist | P1 | **Lindle** |
| 10 | Write journeys end partial | `synth2-renewal`: `8.rfq_doc` / `9.rfq_sandbox` → `blocked_write` | P2 | **Coop** journey split |
| 11 | OCDS ignores tenant | query from shared data (`it` / `procurement`); Poland uncovered | P2 | **Coop** briefing |
| 12 | Redundant OCDS | `oc_coverage` every journey; `oc_recent` overlaps search | P2 | **Coop** recipes |

**Already shipped in Coop (partial):** `isError`→hop error; arg allowlists; foreach; write gate; `quality` counters; trust `data_tenant_id` when principal is `shared`.

---

## 2. P0 — Correctness / honesty

### 2.1 `vendor-risk-analysis` serialization (Lindle)

**Root cause:** Python tool returns `VendorRiskProfile` object → MCP `isError`. Retry cannot help.

- Convert at tool boundary (`dataclasses.asdict` / pydantic `model_dump(mode="json")` + shared `to_jsonable`).
- Loud `TypeError` for unknown types.
- Contract test: `json.dumps` every tool result.

**Acceptance:** `tenant.supplier_risk` foreach all 5 suppliers `status: ok` with JSON `data`.

**Coop:** keep marking `isError` as hop failed (done). Add circuit breaker: same error signature on first 2 foreach items → skip rest as `skipped_after_systematic_failure` (avoids 5 identical crashes).

### 2.2 Stubs never look like success (Coop + mock)

| Today | Target |
|-------|--------|
| `status: ok` + `quality: stubbed` | `status: stubbed` |
| Mock returns `ok:server:tool` string | `{"stub": true, "tool": "…"}` |

- Hop status enum: `ok | stubbed | failed | blocked_write | skipped | partial`.
- Flag `allow_stubs` (default true in compose, **false** for prod tenant journeys).
- `quality.fully_real: bool` + summary string e.g. `"4 of 8 hops real, 4 stubbed"`.

**Acceptance:** no hop with `quality: stubbed` has `status: ok`.

### 2.3 Honest run / Task status (Coop)

| State | Condition |
|-------|-----------|
| `completed` | all hops ok; no stubs (or stubs allowed) |
| `completed_with_warnings` | stubs only, no failures |
| `partial` | some failed/blocked, some ok |
| `failed` | nothing usable / required hop failed |
| `awaiting_human` | write/approval gate |

- Derive Task `status` from hop results (stop hard-coding `completed` for sequences).
- Mark hops `required: true|false` in recipes; optional stub/fail → `partial` not `failed`.
- Foreach: parent `partial` if some items fail; list **leaf** ids in `failed_hops` only (drop duplicate parent id — currently both `3.vendor_risk[i]` and `3.vendor_risk`).

**Synthapse target after fix:**  
`renewal_watch` → `awaiting_human` (not `partial` from blocked writes) · `supplier_risk` → `partial` until Lindle fix · `basic` → `completed` · `conc`/`audit` → `completed_with_warnings` or fail if `allow_stubs: false`.

### 2.4 Tenant identity and trust (Coop Identity)

Today: Service principal `shared` + args `synthapse` → trust shows data tenant (improvement), but still low shared_secret.

- Per-tenant JWT/mTLS; reject `principal_tenant_id != data_tenant_id` without audited `cross_tenant`.
- Tools get tenant from verified context only (adapter already sets `X-Tenant-ID`; stop trusting client `tenantId` for AuthZ).
- Assurance gates: lists ≥ medium; contract text / PII / writes ≥ high.
- Log cross-tenant / low-assurance access.

---

## 3. P1 — Tool logic (mostly Lindle; Coop consumes)

### 3.1 Pagination `list-all-*`

- Params: `limit` (default 50, max 500), `cursor`; response: `total`, `returned`, `next_cursor`, `truncated`.
- Coop: `fetch_all` helper following cursors (cap e.g. 5000) before foreach.

**Evidence:** synthapse lists always length 5 → deps foreach `items: 5` only.

### 3.2 Dependency / risk fan-out over full ID set

- Union IDs from list + renewal + top_risk (Decathlon appeared in risk, not always in first contract page).
- Concurrency limit + per-item timeout; `max_items` + `skipped_items`.
- Report `reconciliation.missing_in_list`.

### 3.3 Currency-aware totals

**Evidence:** `3 contracts expiring in 90 days (total value: 16580.00)` with USD+PLN.

- `totals_by_currency: {USD, PLN}`; legacy `total` null if mixed.
- Optional `total_base` + `fx_rate_date`; Decimal internally.
- Same rule for invoices/spend/concentration.

### 3.4–3.7 Lifecycle, obligations, invoices, empty reasons

- `contract-lifecycle-check` / extend renewals: `expired_active`, `stale_draft`, `as_of`.
- Obligations: buckets `overdue` / `at_risk` / `undated` — never “none” for undated.
- `invoice-overdue-check`; `contract_id` nullable + unlinked share.
- Empty concentration → `empty_reason` → Coop `quality: empty` (slot already in counters).

---

## 4. P2 — Orchestrator design

### 4.1 Write hops → approval flow

**Evidence:** renewal always `blocked_write` on RFQ hops → `ok: false` / `partial`.

- Split read phase vs write phase (`requires: approval`).
- After read: `awaiting_human` + `proposal` + single-use `approval_token` (tenant + proposal hash).
- Follow-up: token + `allow_writes: true` runs only approved writes.
- `dry_run`: simulate with `simulated: true`; blocked write → **`awaiting_human`**, not failed.
- Idempotency keys on writes.

### 4.2 OCDS hops

**Evidence:** same short query across journeys; Poland not in coverage; `oc_coverage` repeated.

- Opt-in only where market data is needed (drop from audit / risk / basic unless required).
- Query from briefing (categories/countries); skip if &lt; 3 chars or country uncovered → `skipped`.
- Cache `oc_coverage` per run (+ TTL); dedupe search/recent by `ocid`.
- Rate-limit awareness.

### 4.3 Schemas, tracing, ignored args

- Output JSON schema per skill; mismatch → hop failed (catches serialize class).
- `data_as_of`, `duration_ms`, `retries`, `source` on hops.
- If tool lists args in `ignored_args` → hop `context_ignored: true`.

### 4.4 Retries + circuit breaker

- Transient vs permanent vs blocked; retry only transient (≤3, backoff).
- Systematic foreach failure → skip remainder (see 2.1).

---

## 5. Output envelope (target)

```json
{
  "run_id": "synth2-renewal",
  "journey": "tenant.renewal_watch",
  "tenant": {"principal": "shared", "data": "synthapse", "assurance": "high"},
  "as_of": "2026-12-18",
  "state": "awaiting_human",
  "ok": false,
  "quality": {
    "real": 5, "stubbed": 2, "empty": 0, "failed": 0,
    "skipped": 0, "awaiting_approval": 2, "fully_real": false,
    "summary": "5 of 9 hops real, 2 stubbed, 2 awaiting approval"
  },
  "warnings": ["2 hops stubbed", "writes need approval"],
  "hops": [],
  "findings": [
    {"severity": "medium", "rule_id": "renewal.window", "entity_id": "…", "evidence": {}}
  ]
}
```

`findings[]` replaces consumers parsing free-text renewal/obligation strings.

---

## 6. Testing

- Lindle: empty / one currency / mixed / missing dates / past ends / multi-page.
- Per-tool: schema + `json.dumps`.
- Coop: status matrix (ok/stubbed/failed/blocked/awaiting); circuit breaker; foreach leaves.
- Security: cross-tenant deny; low assurance deny; ignore forged `tenantId` when bound.
- Write: dry_run no side effects; token single-use; idempotent retry.
- Regression: replay synth2 fixtures → assert new `state` values.

---

## 7. Rollout order

1. Lindle serializer + Coop schema/circuit breaker (unblocks `supplier_risk`)  
2. Stub status + run/Task state machine (`2.2`, `2.3`)  
3. Pagination + ID-union foreach (`3.1`, `3.2`)  
4. Currency / lifecycle / obligations (`3.3`–`3.5`)  
5. Write approval flow (`4.1`) — renewal stops looking “broken”  
6. OCDS scoping + cache (`4.2`)  
7. Real tenant AuthN / assurance (`2.4`) — design early, flag, then enforce  

---

## 8. Open questions

- FX source + base currency for `total_base`?  
- Terminal contract status vocabulary owner (Lindle enum)?  
- Write approval: per item vs per proposal?  
- Keep OCDS for PL tenants if Poland stays uncovered?  
- Confirm Lindle MCP framework (FastMCP / pydantic) for serializer PR.

---

## 9. Suggested data points to track per journey (from synthapse)

Use these as golden fixtures / dashboards:

| Journey | Must be `real` | May stub (dev) | Must not fail silently |
|---------|----------------|----------------|-------------------------|
| `capability.journey.basic` | all 6 Lindle+Pipeworx | none | any stub → CI fail |
| `tenant.renewal_watch` | renewals, contracts, obligations, OCDS | enterprise until real | writes → awaiting_human |
| `tenant.supplier_risk` | suppliers, top_risk, vendor_risk foreach | enterprise/Zavora | serialize → leaf errors |
| `tenant.concentration` | Lindle+Pipeworx | spend sinks | stubs optional |
| `tenant.obligation_audit` | lists + deps foreach | policy/Zavora | empty obligations ≠ clean |

**Numeric smoke from synth2 (baseline to beat):**

| Run | ok | real | stubbed | failed/blocked |
|-----|-----|------|---------|----------------|
| renewal | false | 5 | 2 | 2 blocked_write |
| risk | false | 3 | 4 | 5× vendor serialize |
| concentration | true | 6 | 3 | 0 |
| audit | true | 4 | 4 | 0 (deps foreach ok) |
| basic | true | 6 | 0 | 0 |
