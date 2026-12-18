#!/usr/bin/env bash
# Start ContractPipeline draft and approve the human gate (dry-run friendly).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

RUN_KEY="${1:-ctr:demo-$(date +%s)}"
FLEET_ID="${COOP_DEMO_FLEET_ID:-ProcureIQ}"
COMPANY="${COOP_DEMO_COMPANY:-ProcureIQ}"
WORKFLOW_ID="proc:${FLEET_ID}:contract:${RUN_KEY}"
export TEMPORAL_ADDRESS="${TEMPORAL_ADDRESS:-localhost:7233}"

if ! curl -fsS "http://127.0.0.1:7090/health" >/dev/null 2>&1; then
  echo "Coop is not up — run ./scripts/up.sh first" >&2
  exit 1
fi

echo "==> Starting workflow ${WORKFLOW_ID}"
cargo run -q -p coop-temporal --bin coop-temporal-start -- \
  --run-key "${RUN_KEY}" \
  --fleet-id "${FLEET_ID}" \
  --company "${COMPANY}"

echo "==> Signaling GateDecision approve"
cargo run -q -p coop-temporal --bin coop-temporal-signal -- \
  --workflow-id "${WORKFLOW_ID}" \
  --decision approve \
  --actor operator \
  --wait
