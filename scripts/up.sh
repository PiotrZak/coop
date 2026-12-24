#!/usr/bin/env bash
# Start Coop gateway + Temporal + ContractPipeline worker.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! command -v docker >/dev/null 2>&1; then
  echo "docker is required" >&2
  exit 1
fi

echo "==> Building & starting stack (coop-gateway + Temporal + worker)"
docker compose up --build -d

echo "==> Waiting for Coop /health"
for i in $(seq 1 60); do
  if curl -fsS "http://127.0.0.1:7090/health" >/dev/null 2>&1; then
    break
  fi
  if [[ "$i" -eq 60 ]]; then
    echo "Coop gateway did not become healthy in time" >&2
    docker compose ps >&2
    docker compose logs --tail 40 coop-gateway >&2
    exit 1
  fi
  sleep 2
done

echo "==> Creating fleet procurement (idempotent if already present)"
# Service key → High + fleet:create. Explicit create before connect (PLAN_FLEETS).
curl -sS -X POST "http://127.0.0.1:7090/fleets" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"id":"procurement","name":"ProcureIQ"}' \
  >/dev/null || true

echo "==> Connecting agents-stub as agents-http (Identity-gated)"
# Service key → High trust + agent:register. Stub is in-compose; replace for live Lindle.
curl -fsS -X POST "http://127.0.0.1:7090/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" \
  -H "Content-Type: application/json" \
  -d '{"kind":"agents_http","base_url":"http://agents-stub:8080","auth_secret":"dev-secret","fleet_id":"procurement"}' \
  >/dev/null

echo "==> Waiting for Temporal"
for i in $(seq 1 60); do
  if docker compose exec -T temporal temporal operator cluster health --address temporal:7233 >/dev/null 2>&1; then
    break
  fi
  if [[ "$i" -eq 60 ]]; then
    echo "Temporal did not become healthy in time" >&2
    docker compose ps >&2
    exit 1
  fi
  sleep 2
done

cat <<EOF

Stack is up.

  Coop health    http://127.0.0.1:7090/health
  Coop ready     http://127.0.0.1:7090/ready
  Coop fleets    http://127.0.0.1:7090/fleets
  Temporal UI    http://127.0.0.1:8088/namespaces/default/workflows
  Temporal gRPC  127.0.0.1:7233

  (agents-http stub connected via POST /agents/connect — see docs/OPERATIONS.md)
  (Coop has no HTML homepage — / is 404 by design.)

Demo ContractPipeline draft (dry-run worker):

  ./scripts/demo-draft.sh

Or manually:

  cargo run -p coop-temporal --bin coop-temporal-start -- --run-key ctr:demo-1
  cargo run -p coop-temporal --bin coop-temporal-signal -- \\
    --workflow-id proc:procurement:contract:ctr:demo-1 \\
    --decision approve --actor operator --wait

Stop with:  ./scripts/down.sh
EOF
