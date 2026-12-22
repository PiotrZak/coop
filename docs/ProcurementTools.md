Flow	Start in Lindle	Then continue in
1. Renewal to RFQ	renewal-impact-analysis → contract-dependency-lookup → vendor-risk-analysis	zavora-proc: supplier_list → rfq_create → rfq_respond → rfq_compare → rfq_award
2. Renewal to formal RFP	renewal-impact-analysis → contract-dependency-lookup	pipeworx: oc_tender_search
enterprise-proc: recommend_procurement_method → generate_rfp → review_rfq_rfp_compliance
3. Risky supplier to corrective action	top-risk-suppliers → vendor-risk-analysis	zavora-supplier: list_suppliers → risk_profile → record_audit → raise_scar → update_scar
4. Subprocessor incident to containment	subprocessor-blast-radius → contract-dependency-lookup	zavora-supplier: list_suppliers → assess_risk → raise_scar → set_supplier_status
5. Concentration to second source	supplier-concentration-analysis → n-tier-concentration	zavora-supplier: create_supplier → record_audit → set_qualification → create_rfq

The handoff between servers is the part you have to build:

Take the vendor name and contract details from Lindle.
Find that vendor in the target server with supplier_list or list_suppliers.
If there's one clear match, use that server's ID. If there are several, ask a person.
If there's none, ask before creating the supplier.
Save the pair of IDs so the next run can reuse it.


Procurement flows: Lindle finds, sinks act

Current state

[docs/PLAN_PROCUREMENT_FLOWS.md](docs/PLAN_PROCUREMENT_FLOWS.md) and [crates/coop-recipes/src/lib.rs](crates/coop-recipes/src/lib.rs) still describe scan journeys. tenant.renewal_watch ends with write hops generate_rfq and rfq_create. Those stay. New events are added beside them.

The sequencer already fills sink args from MCP schemas ([skill_meta.rs](crates/coop-recipes/src/skill_meta.rs), [briefing.rs](crates/coop-recipes/src/briefing.rs)) and stops writes unless allow_writes: true. It does not:





match a Lindle vendor name to a Zavora supplier ID



peel Zavora { suppliers: [...] } payloads (extract_data_items only reads data[])



treat contract-dependency as a single object (data is not an array)



save ID pairs across runs



pause for RFQ quantities, deadline, or created_by

Live schemas: [crates/coop-recipes/mcp-tool-schemas.json](crates/coop-recipes/mcp-tool-schemas.json).

Five flows

Lindle finds the problem. The other server acts.





Flow 1 tenant.renewal_rfq — Lindle renewal-impact-analysis → contract-dependency-lookup → vendor-risk-analysis, then mcp-zavora-proc supplier_list → rfq_create → rfq_respond → rfq_compare → rfq_award



Flow 2 tenant.renewal_rfp — Lindle renewals + contract deps, then pipeworx oc_tender_search, then mcp-enterprise-proc recommend_procurement_method → generate_rfp → review_rfq_rfp_compliance



Flow 3 tenant.risk_scar — Lindle top-risk-suppliers → vendor-risk-analysis, then mcp-zavora-supplier list_suppliers → risk_profile → record_audit → raise_scar → update_scar



Flow 4 tenant.subprocessor_contain — Lindle subprocessor-blast-radius → contract-dependency-lookup, then list_suppliers → assess_risk → raise_scar → set_supplier_status



Flow 5 tenant.second_source — Lindle supplier-concentration-analysis → n-tier-concentration, then create_supplier → record_audit → set_qualification → create_rfq

Keep risk.renewal.market_scan, existing tenant.* hops, and the contract pipeline.

Handoff (shared)

Take vendor name and contract details from Lindle. Find that vendor on the target server with supplier_list (zavora-proc) or list_suppliers (zavora-supplier). Both return { count, suppliers } with id and name. Neither list tool accepts a name filter, so match in Coop.





Reuse a saved pair for this tenant + server + Lindle name when present.



Else exact name match (case-insensitive). One match → use that server’s id.



Several matches → human gate, return candidates.



None → human gate asking whether to create. Do not call supplier_create / create_supplier until the user says yes and supplies required create fields (supplier_create needs name, category, country).



Save { tenant_id, server, lindle_name, sink_supplier_id } on the run result and reuse it on the next call via data.id_map. Persist to Redis when the gateway store is present so the next process run can reuse it.

Do not copy a Lindle name into supplier_id. Current alias fill in [skill_meta.rs](crates/coop-recipes/src/skill_meta.rs) maps supplier_id from supplier_name / name; stop that for Zavora hops.

Ask the user for fields Lindle does not own: RFQ quantities, deadline, created_by, budget, audit findings, quotes. Never guess them. Contract lines can be proposed in the draft (description, quantity_committed → quantity) but the approval gate still collects or confirms items, deadline, and created_by.

First slice: flow 1 through RFQ draft

flowchart TD
  renewals[renewal-impact-analysis] --> deps[foreach contract-dependency-lookup]
  deps --> risk[foreach vendor-risk-analysis]
  risk --> listZ[supplier_list]
  listZ --> match[match Lindle name to Zavora id]
  match -->|one| draft[propose rfq_create inputs]
  match -->|many or none| askMatch[human match or create]
  askMatch --> draft
  draft --> gate[human.approve_rfq_inputs]
  gate --> stop[stop: draft only]

Hop table for on: tenant.renewal_rfq in this slice:





1.renewals — mcp-lindle / renewal-impact-analysis (days_ahead). Rows: supplier_name, contract_id, title, value, end_date



2.deps — foreach contract-dependency-lookup with contract_id. Payload is one object: supplier_name, lines[] (description, quantity_committed, unit_price)



3.vendor_risk — foreach vendor-risk-analysis with vendor_name



4.suppliers_z — mcp-zavora-proc / supplier_list



5.match — resolve IDs; pause on ambiguous or missing



6.rfq_draft — human gate human.approve_rfq_inputs. Return proposed rfq_create args: title, items, supplier_ids, deadline, created_by

Do not run rfq_create in this slice. That tool sends the RFQ to suppliers. The write gate alone is not enough; the recipe ends at the approval hop.

rfq_create required schema: title, items, supplier_ids, deadline, created_by. Items in Zavora code are { description, quantity, unit }.

Later continuation (documented, not in this slice): approved inputs → rfq_create with allow_writes → pause for supplier quotes (rfq_respond needs rfq_id, supplier_id, unit_prices, lead_time_days) → rfq_compare → pause for award → rfq_award.

Probe rfq_compare early

The live schema requires po_id, not rfq_id. In /tmp/coop-mcp-src/mcp-procurement/src/server.rs, rfq_compare looks up RFQs by input.po_id (// reusing PoIdInput for rfq_id). Coop must pass the created rfq_id in the po_id field. Unit-test that mapping now so later wiring does not send a purchase-order id.

Docker compose Zavora fronts are still [scripts/mock_mcp_http.py](scripts/mock_mcp_http.py) stubs. Live flow 1 needs the real mcp-procurement HTTP bridge, not the stub.

Implementation





Rewrite [docs/PLAN_PROCUREMENT_FLOWS.md](docs/PLAN_PROCUREMENT_FLOWS.md) with the five flows, handoff rules, schema fields, and the flow 1 first-slice hop table. Keep market-scan notes.



Add the five on events in [lib.rs](crates/coop-recipes/src/lib.rs). Implement hops only for flow 1 through the draft gate. Register the other four as planned hop tables (or stub sequences) so stage_for knows the names; do not execute their write hops yet.



In [mcp_payload.rs](crates/coop-recipes/src/mcp_payload.rs): peel suppliers[]; treat a single contract-dependency data object as one item; map foreach contract_id from renewal rows.



Add a small name-match helper: one / many / none, plus reuse of id_map.



In [procurement/mod.rs](crates/coop-a2a/src/adapters/demo/procurement/mod.rs): run the match after supplier_list; attach candidates to the human gate; stop at RFQ draft; include id_map and proposed rfq_create args on the awaiting_human artifact. Missing RFQ fields stay empty and listed as questions.



Tests: hop table; one-match vs many vs none; no guessed deadline/quantity; rfq_create not called; rfq_compare uses po_id = rfq_id.



Live check: real Zavora proc + Lindle tenant, on: tenant.renewal_rfq, confirm stop before rfq_create.

Out of this slice





Flows 2–5 execution



Calling rfq_create, rfq_respond, rfq_compare, rfq_award



Auto-creating suppliers



Replacing current tenant.renewal_watch

