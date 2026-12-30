# `coop-recipes`

Shared workflow hop recipes — defines *what* hops run in a journey (not *when*).

## Architecture (Clean Architecture)

| Layer | Files | Responsibility |
|---|---|---|
| `src/lib.rs` | `lib.rs` | Clean root facade re-exporting all layers & default procurement helpers |
| `src/domain/` | `outcome.rs`, `schema.rs`, `sequence.rs` | Value objects (`SequenceHop`, `ToolSchema`, `RunState`), arg shaping, quality reporting |
| `src/application/` | `mod.rs`, `briefing.rs` | `StaticCatalog`, `SequenceResolver`, `parse_hops`, `BriefingEngine` |
| `src/infrastructure.rs` | `infrastructure.rs` | MCP envelope extraction/classification, country & legal-suffix lookup tables |
| `src/procurement/` | `mod.rs`, `recipes.rs` | Built-in procurement recipe table (`PROCUREMENT_RECIPES`), `agents`, `events`, `rules`, and hop builders |
| `tests/` | `recipes.rs` | Integration tests covering resolution, briefing, and procurement journeys |

Root-level functions in `src/lib.rs` provide the default-wired procurement/MCP facade used by `coop-a2a` and `coop-temporal`.

## Available Flows (Domain: `procurement`)

All built-in recipes belong to the `procurement` domain and are grouped by `category`:

### 1. Signals (`category: signals`)

- **`risk.renewal.market_scan`** (backed by `mcp_pull_push()`)
  - Pulls supplier catalog (`1.signal.suppliers`), top risky suppliers (`1.signal.risk`), and renewal impact (`1.signal.renewals`) from `mcp-lindle`.
  - Fans out **`foreach`** `2.market.search` (`exa` / `web_search_exa`, `query` ← `supplier_name`) for each risky supplier from `1.signal.risk`.

### 2. Capability (`category: capability`)

- **`capability.journey`**
  - Starts with `mcp_pull_push()` (`mcp-lindle` signals → per-supplier `exa` / `web_search_exa`).
  - Continues with HTTP/MAS analysis & execution hops:
    - `2.analyze.investigate` (`agents-http` / `investigate.execute`)
    - `2.analyze.correlate` (`agents-http` / `correlate.execute`)
    - `2.analyze.finance` (`mas` / `finance.read`)
    - `3.decide` (`mas` / `vote`)
    - `4.negotiate.mas` (`mas` / `negotiate.execute`)
    - `4.negotiate.lindle` (`agents-http` / `lindle.negotiate`)
    - `5.act.contract_request` (`agents-http` / `contract.request`)
    - `6.audit.runs` (`agents-http` / `runs.read`)

### 3. Tenant Scenarios (`category: tenant_scenario`)

- **`tenant.renewal_watch`**
  - Pulls renewals, contracts, and obligations from `mcp-lindle`.
  - Fans out `4.search` (`exa` / `web_search_exa`) per renewing supplier from `1.renewals`.
  - Checks policy & budget (`mcp-enterprise-proc`: `search_policy`, `check_budget_availability`).
  - Write hops (require `dry_run` or `allow_writes: true`): `7.rfq_doc` (`mcp-enterprise-proc` / `generate_rfq`), `8.rfq_sandbox` (`mcp-zavora-proc` / `rfq_create`).
- **`tenant.supplier_risk`**
  - Pulls suppliers and top-risk suppliers from `mcp-lindle`, fans out `3.vendor_risk` (`vendor-risk-analysis`) per risky supplier.
  - Evaluates enterprise risk & policy (`mcp-enterprise-proc`), scorecard & item sources (`mcp-zavora-supplier`).
  - Fans out `8.search` (`exa` / `web_search_exa`) per risky supplier from `2.top_risk`.
- **`tenant.concentration`**
  - Pulls suppliers, concentration analysis, and top-risk suppliers from `mcp-lindle`.
  - Fans out `4.search` (`exa` / `web_search_exa`) per risky supplier from `3.risk`.
  - Fetches spend & source data (`mcp-enterprise-proc` / `spend_by_category`, `mcp-zavora-proc` / `spend_analysis`, `mcp-zavora-supplier` / `find_item_sources`).
- **`tenant.obligation_audit`**
  - Pulls contracts, invoices, and obligations from `mcp-lindle`, fans out `4.deps` (`contract-dependency-lookup`) per contract from `1.contracts`.
  - Cross-checks policy (`mcp-enterprise-proc` / `search_policy`), suppliers & spend (`mcp-zavora-proc`), and SRM suppliers (`mcp-zavora-supplier`).

### 4. Contract Pipeline (`category: contract_pipeline`)

Sequential stage chain resolved via `next_event(...)`:

1. **`contract.pipeline.draft`** → next: `contract.pipeline.negotiate`
   - `1` `contract.request`, `2` `contract.draft`, `3` `contract.dpa` (`agents-http`), then human gate `4` `human.review_drafts`.
2. **`contract.pipeline.negotiate`** → next: `contract.pipeline.close`
   - `1` `negotiate.execute` (`mas`), `2` `lindle.negotiate` (`agents-http`), then human gate `3` `human.approve_terms`.
3. **`contract.pipeline.close`** → terminal
   - `1` `vote`, `2` `vote` (`mas`), then human gates `3` `human.legal_approval` and `4` `human.signature`.
