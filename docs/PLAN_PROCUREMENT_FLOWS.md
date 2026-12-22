# Plan — Procurement transaction flows

**Status:** live hop tables + briefing rules after `acme` / `synthapse` market-scan runs  
**Spine:** [PLAN_MCP_PROCUREMENT.md](./PLAN_MCP_PROCUREMENT.md) · [PLAN_ORCHESTRATOR_TOOLS.md](./PLAN_ORCHESTRATOR_TOOLS.md) · recipes in [`coop-recipes`](../crates/coop-recipes/src/lib.rs)

Coop runs these as `procurement.sequence` hops. Lindle is the tenant source. Pipeworx is the OCDS sink. Enterprise / Zavora hops are later sinks on the `tenant.*` journeys.

Invoke:

```bash
curl -sS -X POST http://127.0.0.1:7090/a2a \
  -H 'Authorization: Bearer gateway-service-key' \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":"scan","method":"message/send","params":{
    "skill":"procurement.sequence",
    "target_agent":"procurement-orchestrator",
    "message":{"role":"user","parts":[{"kind":"data","data":{
      "on":"risk.renewal.market_scan",
      "data":{"tenant_id":"synthapse","limit":3}
    }}]}
  }}'
```

Pass `data.tenant_id`. `dry_run: true` plans hops without calling MCPs.

---

## Flow catalog

| `on` | Question | Path |
|------|----------|------|
| `risk.renewal.market_scan` | Which risky / renewing suppliers have public tenders? | Lindle catalog + risk + renewals → Pipeworx coverage → tender search per supplier |
| `capability.journey` | Full capability path | market scan hops, then MAS / agents-http |
| `tenant.renewal_watch` | Renewals → alternatives → RFQ? | Lindle renewals/contracts/obligations → Pipeworx → enterprise policy/budget/RFQ → Zavora RFQ |
| `tenant.supplier_risk` | Who is risky, and what does the market / SRM view show? | Lindle suppliers/risk → enterprise + Zavora SRM → Pipeworx tenders |
| `tenant.concentration` | Single-source risk and spend elsewhere? | Lindle concentration/risk → Pipeworx coverage/tenders/recent → spend sinks |
| `tenant.obligation_audit` | Contracts, invoices, obligations vs policy/spend? | Lindle contracts/invoices/obligations/deps → enterprise policy → Zavora |
| `contract.pipeline.draft` | Request → draft → DPA → review | agents-http, then human gate |
| `contract.pipeline.negotiate` | MAS + Lindle negotiate → approve terms | MAS / agents-http, then human gate |
| `contract.pipeline.close` | Votes → legal → signature | MAS, then human gates |

Write hops (`generate_rfq`, `rfq_create`) need `dry_run` or `allow_writes: true`.

---

## `risk.renewal.market_scan`

This is the short Lindle → Pipeworx flow. Same hops open `capability.journey`.

| Hop | Agent / skill | Role |
|-----|---------------|------|
| `1.signal.suppliers` | `mcp-lindle` / `list-all-suppliers` | Catalog used to fill `country` / `industry` when risk or renewal rows omit them |
| `1.signal.risk` | `mcp-lindle` / `top-risk-suppliers` | High-risk supplier names |
| `1.signal.renewals` | `mcp-lindle` / `renewal-impact-analysis` | Renewing contracts and supplier names |
| `2.market.coverage` | `pipeworx` / `oc_coverage` | Covered OCDS countries |
| `3.market.tenders` | `pipeworx` / `oc_tender_search` | One search per unique supplier from risk **and** renewals, cap 10 |

```text
list-all-suppliers ─┐
top-risk-suppliers ─┼─ briefing (name, country, industry)
renewal-impact ─────┘
        │
        ▼
   oc_coverage  → covered country names
        │
        ▼
   oc_tender_search  per supplier
        │  1. query = supplier_name + covered country
        │  2. if empty, query = short name (drop legal suffix)
        │  3. if empty, query = industry / category
        ▼
   hop result
```

### Briefing

Sink args come from MCP `tools/list` schemas. Briefing fills only empty keys the schema accepts.

| Sink field | Source |
|------------|--------|
| `query` | this supplier’s `supplier_name` / `name` |
| `country` | this supplier’s country, else catalog match by name, else dominant country on risk/renewal hops |
| `industry` | this supplier’s `industry` / `category`, else catalog match, else signal hops |

Country codes map onto coverage names (`UR` → `Uruguay`, `IT` → `Italy`). A search with `query` + `country` runs only when that country is in `oc_coverage`. Missing country skips with `missing_country`. A country outside coverage skips with `uncovered_country:…`. Unscoped Pipeworx searches time out.

`list-all-suppliers` ignores the shared `limit` so the catalog is not truncated to the tender `limit`.

### Search fallback

1. Search the full supplier name in the covered country.
2. If the payload is empty and the name has a legal suffix (`Sp. z o.o.`, `GmbH`, `LLC`, …), retry the short name.
3. If still empty and the supplier has `industry` / `category`, retry `query = industry`.
4. Keep the last search result. Empty is still `status: ok` when the tool succeeds.

Pipeworx `query` matches tender title, buyer, and description. Award-supplier names match only when they also appear in that text.

---

## Other tenant flows

### `tenant.renewal_watch`

| Hop | Skill |
|-----|--------|
| `1.renewals` | `renewal-impact-analysis` |
| `2.contracts` | `list-all-contracts` |
| `3.obligations` | `obligation-status-check` |
| `4.coverage` | `oc_coverage` |
| `5.tenders` | foreach `oc_tender_search` per renewing `supplier_name` |
| `6.policy` | `search_policy` |
| `7.budget` | `check_budget_availability` |
| `8.rfq_doc` | `generate_rfq` (write) |
| `9.rfq_sandbox` | `rfq_create` (write) |

### `tenant.supplier_risk`

| Hop | Skill |
|-----|--------|
| `1.suppliers` | `list-all-suppliers` |
| `2.top_risk` | `top-risk-suppliers` |
| `3.vendor_risk` | foreach `vendor-risk-analysis` |
| `4.assess` | `assess_supplier_risk` |
| `5.policy` | `search_policy` |
| `6.scorecard` | `scorecard` |
| `7.sources` | `find_item_sources` |
| `8.tenders` | foreach `oc_tender_search` per risk name |

### `tenant.concentration`

| Hop | Skill |
|-----|--------|
| `1.suppliers` | `list-all-suppliers` |
| `2.concentration` | `supplier-concentration-analysis` |
| `3.risk` | `top-risk-suppliers` |
| `4.coverage` | `oc_coverage` |
| `5.tenders` | foreach `oc_tender_search` |
| `6.recent` | `oc_recent` |
| `7.spend_cat` | `spend_by_category` |
| `8.spend_z` | `spend_analysis` |
| `9.sources` | `find_item_sources` |

### `tenant.obligation_audit`

| Hop | Skill |
|-----|--------|
| `1.contracts` | `list-all-contracts` |
| `2.invoices` | `list-all-invoices` |
| `3.obligations` | `obligation-status-check` |
| `4.deps` | foreach `contract-dependency-lookup` |
| `5.policy` | `search_policy` |
| `6.suppliers_z` | `supplier_list` |
| `7.spend_z` | `spend_analysis` |
| `8.srm` | `list_suppliers` |

### Contract pipeline

| `on` | Hops |
|------|------|
| `contract.pipeline.draft` | `contract.request` → `contract.draft` → `contract.dpa` → `human.review_drafts` |
| `contract.pipeline.negotiate` | MAS `negotiate.execute` → `lindle.negotiate` → `human.approve_terms` |
| `contract.pipeline.close` | MAS `vote` → MAS `vote` → `human.legal_approval` → `human.signature` |

---

## Live evidence

### Tenant `acme`

Lindle risk rows carry `country: UR` and `industry: Manufacturing`. Renewal rows carry names only; country/industry come from the catalog or risk hops.

Observed:

- Coverage lists Uruguay.
- Each of 7 unique suppliers searched `Uruguay`.
- Full names missed. Industry fallback searched `Manufacturing` + `Uruguay` and returned `count: 0` (Uruguay publisher text is Spanish).
- A separate Italy probe, **not** this tenant flow, found marketplace rows for `CONSCOOP` and for `Manufacturing`.

### Tenant `synthapse`

First run failed: risk/renewal rows had names only, searches ran with no country, Pipeworx timed out, the third supplier was skipped after two timeouts.

Lindle facts:

| Supplier | On risk/renewal hops | On `list-all-suppliers` |
|----------|----------------------|-------------------------|
| Decathlon Sp. z o.o. | name only | name only |
| Subhash Chand Samot | name only | name only |
| Vitoria Pinheiro | name only | name only |

A few other catalog rows have `US` / `Poland`. Poland is not a Pipeworx search country. `Decathlon` + `Italy` returns 1 row; `Decathlon Sp. z o.o.` + `Italy` returns 0. That Italy hit is a probe, not a synthapse briefing country.

After the country-scope repair, tender hops skip instead of timing out when the supplier has no covered country.

---

## Remaining work

1. **Rebuild gateway** after the latest briefing change, then re-run `synthapse` and `acme`. Confirm synthapse skips with `missing_country` when the three risk names have no country, and acme still searches `Uruguay`.
2. **Do not inherit country from unrelated catalog rows.** A named supplier search uses that supplier’s country, or the risk/renewal hops, not `10Clouds` / `US`.
3. **Quality tally:** skipped tender children should count in `quality.skipped`.
4. **Lindle gaps (flag only):** synthapse risk scores are `1.0`; several suppliers have no country/industry; `vendor-risk-analysis` / `supplier-lookup` can return non-JSON-serializable profiles.
5. **Coverage vs search:** `oc_coverage` lists Germany; `oc_tender_search` rejects `Germany` / `Poland` / `US`. Keep using coverage names that search accepts.
6. **Hop ids:** `1.signal.risk` / `2.top_risk` / `3.risk` are the same Lindle skill. Align later.
7. **README hop table** still describes the old 4-hop scan (`1.signal.risk` first, renewals unused). Update it to the 5-hop table above.

---

## Check

```bash
cargo test -p coop-recipes --lib
cargo test -p coop-a2a --lib adapters::demo::procurement

# after gateway rebuild
# tenant acme  → Uruguay searches, industry fallback
# tenant synthapse → no timeout; skip when country is missing or uncovered
```
