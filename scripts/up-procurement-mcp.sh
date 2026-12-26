#!/usr/bin/env bash
# Local Coop + procurement MCP bridges + Lindle (tenant acme) + MCP connect.
#
#   ./scripts/up-procurement-mcp.sh
#
# Requires .env with:
#   AGENTS_SERVICE_URL / AGENTS_INTERNAL_SECRET  (live Lindle)
#   PIPEWORX_API_KEY                             (Open Contracting; optional but recommended)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

if ! command -v docker >/dev/null 2>&1; then
  echo "docker is required" >&2
  exit 1
fi
if ! command -v jq >/dev/null 2>&1; then
  echo "jq is required" >&2
  exit 1
fi

COOP_URL="${COOP_URL:-http://127.0.0.1:7090}"
KEY="${COOP_API_KEY:-gateway-service-key}"
TENANT="${LINDLE_TENANT_ID:-acme}"

echo "==> Starting Coop stack + procurement MCP bridges"
docker compose -f docker-compose.yml -f docker-compose.procurement-mcp.yml \
  --profile procurement-mcp up --build -d

echo "==> Waiting for Coop /health"
for i in $(seq 1 90); do
  if curl -fsS "${COOP_URL}/health" >/dev/null 2>&1; then
    break
  fi
  if [[ "$i" -eq 90 ]]; then
    echo "Coop gateway did not become healthy" >&2
    docker compose -f docker-compose.yml -f docker-compose.procurement-mcp.yml ps >&2
    docker compose -f docker-compose.yml -f docker-compose.procurement-mcp.yml logs --tail 40 coop-gateway >&2
    exit 1
  fi
  sleep 2
done

echo "==> Waiting for MCP bridges"
for port in 7801 7802 7803; do
  for i in $(seq 1 30); do
    if curl -fsS "http://127.0.0.1:${port}/health" >/dev/null 2>&1; then
      break
    fi
    if [[ "$i" -eq 30 ]]; then
      echo "MCP bridge on :${port} not healthy" >&2
      exit 1
    fi
    sleep 1
  done
done

echo "==> Creating fleet procurement"
curl -sS -X POST "${COOP_URL}/fleets" \
  -H "Authorization: Bearer ${KEY}" \
  -H "Content-Type: application/json" \
  -d '{"id":"procurement","name":"ProcureIQ"}' \
  >/dev/null || true

connect_agents_http() {
  local url="$1" secret="$2" label="$3"
  echo "==> Connecting ${label} as agents-http (default_tenant_id=${TENANT})"
  curl -fsS -X POST "${COOP_URL}/agents/connect" \
    -H "Authorization: Bearer ${KEY}" \
    -H "Content-Type: application/json" \
    -d "$(jq -n \
      --arg url "$url" \
      --arg secret "$secret" \
      --arg tenant "$TENANT" \
      '{kind:"agents_http",id:"agents-http",base_url:$url,auth_secret:$secret,fleet_id:"procurement",default_tenant_id:$tenant}')"
  echo
}

if [[ -n "${AGENTS_SERVICE_URL:-}" && -n "${AGENTS_INTERNAL_SECRET:-}" ]]; then
  if ! connect_agents_http "$AGENTS_SERVICE_URL" "$AGENTS_INTERNAL_SECRET" "live Lindle"; then
    echo "WARN: live Lindle connect failed — falling back to agents-stub" >&2
    connect_agents_http "http://agents-stub:8080" "dev-secret" "agents-stub"
  fi
else
  connect_agents_http "http://agents-stub:8080" "dev-secret" "agents-stub (no AGENTS_SERVICE_URL)"
fi

# URLs must be reachable from inside coop-gateway container.
export MCP_ENTERPRISE_PROC_URL="${MCP_ENTERPRISE_PROC_URL:-http://mcp-enterprise-proc:8080/mcp/}"
export MCP_ZAVORA_PROC_URL="${MCP_ZAVORA_PROC_URL:-http://mcp-zavora-proc:8080/mcp/}"
export MCP_ZAVORA_SUPPLIER_URL="${MCP_ZAVORA_SUPPLIER_URL:-http://mcp-zavora-supplier:8080/mcp/}"
export COOP_URL KEY
export MCP_FOR_AGENT="${MCP_FOR_AGENT:-agents-http}"
export LINDLE_TENANT_ID="$TENANT"

./scripts/connect-procurement-mcps.sh

cat <<EOF

Procurement MCP stack is up.

  Coop            ${COOP_URL}
  Fleet           ${COOP_URL}/fleets/procurement
  Lindle tenant   ${TENANT}
  MCP bridges     :7801 enterprise · :7802 zavora-proc · :7803 zavora-supplier
  Open Contracting via Pipeworx (PIPEWORX_API_KEY ${PIPEWORX_API_KEY:+set}${PIPEWORX_API_KEY:-unset})

Stop with:
  docker compose -f docker-compose.yml -f docker-compose.procurement-mcp.yml --profile procurement-mcp down
EOF
