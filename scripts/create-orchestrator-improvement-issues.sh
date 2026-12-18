#!/usr/bin/env bash
# Create GitHub issues from docs/TODO_ORCHESTRATOR_IMPROVEMENTS.md (P0–P3).
# Requires: gh auth login · jq
#
#   ./scripts/create-orchestrator-improvement-issues.sh           # all
#   ./scripts/create-orchestrator-improvement-issues.sh --p0-only
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
command -v gh >/dev/null || { echo "gh required"; exit 1; }
command -v jq >/dev/null || { echo "jq required"; exit 1; }
gh auth status >/dev/null

P0_ONLY=0
[[ "${1:-}" == "--p0-only" ]] && P0_ONLY=1

ensure_label() {
  local name="$1" color="$2" desc="$3"
  gh label create "$name" --color "$color" --description "$desc" 2>/dev/null || true
}

ensure_label "P0" "B60205" "Blocker / correctness-safety"
ensure_label "P1" "D93F0B" "Data quality"
ensure_label "P2" "FBCA04" "Workflow design"
ensure_label "P3" "0E8A16" "Governance / observability"
ensure_label "orchestrator" "1D76DB" "procurement.sequence / recipes"
ensure_label "bug" "d73a4a" "Something isn't working"
ensure_label "enhancement" "a2eeef" "New feature or request"
ensure_label "security" "EE0701" "Security / trust"
ensure_label "governance" "5319E7" "Approval / write gates"
ensure_label "data" "C5DEF5" "Lindle / graph data quality"
ensure_label "workflow" "BFDADC" "Scenario / hop design"
ensure_label "tech-debt" "FEF2C0" "Tech debt"
ensure_label "privacy" "BFD4F2" "Personal data"
ensure_label "observability" "D4C5F9" "Run quality / alerts"

create_issue() {
  local title="$1" body="$2"
  shift 2
  local labels=("$@")
  local args=(--title "$title" --body "$body")
  local l
  for l in "${labels[@]}"; do
    args+=(--label "$l")
  done
  echo "→ $title"
  gh issue create "${args[@]}"
}

DOC="See also: docs/TODO_ORCHESTRATOR_IMPROVEMENTS.md (synthapse run evidence)."

create_issue \
  "P0: Failed MCP hops reported as status ok" \
  "$(cat <<EOF
## Problem
A hop with \`isError: true\` is still marked \`status: "ok"\`, and the run reports \`ok: true\`.

## Evidence
- \`contract-dependency-lookup\` failed (missing \`contract_id\`) but hop status ok
- \`vendor-risk-analysis\` failed (missing \`vendor_name\`) but hop status ok

## Acceptance
- [ ] Hop with \`isError: true\` → \`status: "error"\` + error message
- [ ] Run → \`ok: false\`, or \`partial: true\` + \`failed_hops\`
- [ ] Unit test: error hop inside a sequence

$DOC
EOF
)" bug orchestrator P0

create_issue \
  "P0: Map tool arguments per skill schema (stop spraying shared payload)" \
  "$(cat <<EOF
## Problem
Every hop receives the same generic payload (\`days_ahead\`, \`limit\`, \`query\`, \`tenantId\`, \`prior_hops\`). Tools that need identifiers get none.

## Evidence
- Missing \`contract_id\` / \`vendor_name\` failures
- Pipeworx \`ignored_args\` on every call; hints \`days_ahead\` → \`days\`

## Acceptance
- [ ] Declared input schema per skill; orchestrator builds args from it
- [ ] Unresolved required args fail the hop before call
- [ ] No \`ignored_args\` on a normal run

$DOC
EOF
)" bug orchestrator P0

create_issue \
  "P0: Fan-out hops that need entity IDs (foreach prior hop)" \
  "$(cat <<EOF
## Problem
\`contract-dependency-lookup\` and \`vendor-risk-analysis\` are called once with no ID. They need once-per contract/vendor from earlier hops.

## Acceptance
- [ ] Step can declare \`foreach: <prior_hop>.data[*].id\`
- [ ] Results aggregated; per-item errors kept
- [ ] Cap + pagination guard on fan-out

$DOC
EOF
)" enhancement orchestrator P0

create_issue \
  "P0: Gate write skills (generate_rfq / rfq_create) behind dry_run or human approval" \
  "$(cat <<EOF
## Problem
Sequences include write-capable skills with \`dry_run: false\` and no \`awaiting_human\`. Stubs today; nothing blocks a real write.

## Acceptance
- [ ] Skills tagged \`read\` | \`write\` in registry
- [ ] Write skills require \`dry_run: true\` or explicit human approval
- [ ] Audit log records who/what triggered each write

$DOC
EOF
)" security governance P0

create_issue \
  "P0: Align trust tenant_id with tool tenantId (raise assurance)" \
  "$(cat <<EOF
## Problem
\`coop_trust\` shows \`assurance: low\`, \`proof: shared_secret\`, \`tenant_id: shared\` while args carry \`tenantId: synthapse\`.

## Acceptance
- [ ] Per-tenant credentials for prod reads
- [ ] Trust \`tenant_id\` must match arg \`tenantId\` or reject
- [ ] Test: cannot read another tenant data

$DOC
EOF
)" security P0

if [[ "$P0_ONLY" -eq 1 ]]; then
  echo "done (P0 only)"
  exit 0
fi

create_issue \
  "P1: List MCP tools silently cap at 5 — expose total/cursor and page" \
  "$(cat <<EOF
## Evidence
Contracts/invoices/suppliers return exactly 5; other counterparties missing from lists.

## Acceptance
- [ ] \`total\` / \`limit\` / \`offset\` or \`next_cursor\`
- [ ] Orchestrator pages or marks \`truncated: true\`
- [ ] Summaries use real total

$DOC
EOF
)" bug data P1

create_issue \
  "P1: Risk score must not default to constant 1.0" \
  "$(cat <<EOF
## Evidence
All rows in \`top-risk-suppliers\` are \`1.0\`.

## Acceptance
- [ ] Missing score → \`null\`
- [ ] Scoring method documented
- [ ] Unscored excluded or labeled

$DOC
EOF
)" bug data P1

create_issue \
  "P1: Link contracts to supplier master (no filename-as-name)" \
  "$(cat <<EOF
## Problem
Suppliers without contracts; counterparties missing from supplier list; filename as \`supplier_name\`.

## Acceptance
- [ ] Every contract has resolvable \`supplier_id\`
- [ ] Never write filename into \`supplier_name\`
- [ ] Reconciliation report for unlinked contracts

$DOC
EOF
)" bug data P1

create_issue \
  "P1: Do not sum mixed currencies without conversion" \
  "$(cat <<EOF
## Evidence
\`renewal-impact-analysis\` total mixes PLN + USD.

## Acceptance
- [ ] Totals per currency or converted with documented rate/date
- [ ] Output shows per-currency map or converted total + basis

$DOC
EOF
)" bug P1

create_issue \
  "P1: Refresh stale contract and invoice statuses" \
  "$(cat <<EOF
## Evidence
Past end_date still signed/draft; invoices pending past due.

## Acceptance
- [ ] Job: contracts → expired after end (unless renewed)
- [ ] Invoices past due → overdue
- [ ] Missing due dates warn at import

$DOC
EOF
)" data P1

create_issue \
  "P1: obligation-status-check must distinguish none-due vs none-modeled" \
  "$(cat <<EOF
## Problem
Reports no overdue obligations while expired contracts / late invoices exist. Same class of issue for concentration empty messages.

## Acceptance
- [ ] Distinguish none due vs none modeled
- [ ] Derive from contracts/invoices or say unsupported
- [ ] Same for concentration empty results

$DOC
EOF
)" bug P1

create_issue \
  "P2: Stub MCP hops must return mock:true or be excluded from prod sequences" \
  "$(cat <<EOF
## Problem
\`mcp-enterprise-proc\` / \`mcp-zavora-*\` return \`ok:server:tool\` strings with no payload.

## Acceptance
- [ ] Stubs return \`mock: true\` and excluded from prod — or real data
- [ ] Orchestrator flags hops with no structured payload as \`empty\`

$DOC
EOF
)" tech-debt P2

create_issue \
  "P2: Derive OCDS queries from tenant; skip when country uncovered" \
  "$(cat <<EOF
## Evidence
Literal \`query: procurement\` → same DE tenders; Poland not in coverage.

## Acceptance
- [ ] Queries from tenant categories/industries + country
- [ ] Coverage cached; skip OCDS if uncovered
- [ ] OCDS only where market data is needed

$DOC
EOF
)" enhancement workflow P2

create_issue \
  "P2: Document scenarios; unify hop IDs; cache shared hops" \
  "$(cat <<EOF
## Evidence
Mixed \`0.pull.*\` vs \`1.*\` IDs; repeated hops; no goal/output schema.

## Acceptance
- [ ] Each scenario: goal, inputs, steps, expected output schema
- [ ] One hop-id convention; parallel where independent
- [ ] Shared hops cached within a run

$DOC
EOF
)" workflow P2

create_issue \
  "P3: Personal-data classification for individual contracts / docs" \
  "$(cat <<EOF
## Problem
Internship / individual contracts under shared tenant trust context.

## Acceptance
- [ ] Classification + retention
- [ ] Access review + masking
- [ ] Flag personal-data contracts on import

$DOC
EOF
)" privacy P3

create_issue \
  "P3: Run-level quality report in orchestrator response" \
  "$(cat <<EOF
## Acceptance
- [ ] Summary: real / empty / stubbed / failed; truncation; freshness
- [ ] In response, not only logs
- [ ] Alerts when prod scenario has failed or stubbed hops

$DOC
EOF
)" observability P3

echo "done"
