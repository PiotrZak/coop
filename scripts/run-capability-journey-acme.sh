#!/usr/bin/env bash
# Basic capability journey for tenant acme:
#   agents-http tenant_profile.read → pipeworx oc_coverage → pipeworx oc_tender_search
#
# Prerequisites: coop-gateway up (COOP_PROCUREMENT_ORCHESTRATOR=1), fleet procurement.
#   ./scripts/up-procurement-mcp.sh   # or compose + connect
#   ./scripts/run-capability-journey-acme.sh
#
# Env (.env):
#   AGENTS_SERVICE_URL / AGENTS_INTERNAL_SECRET   Lindle agents-http
#   PIPEWORX_API_KEY                              optional Bearer
#   LINDLE_TENANT_ID=acme
# Optional full recipe dry-run: DRY_RUN_FULL=1
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

command -v jq >/dev/null || { echo "jq required" >&2; exit 1; }

COOP_URL="${COOP_URL:-http://127.0.0.1:7090}"
KEY="${COOP_API_KEY:-gateway-service-key}"
TENANT="${LINDLE_TENANT_ID:-acme}"
AUTH=( -H "Authorization: Bearer ${KEY}" -H "Content-Type: application/json" )

connect() {
  echo "→ connect $1"
  curl -fsS -X POST "${COOP_URL}/agents/connect" "${AUTH[@]}" -d "$2"
  echo
}

echo "==> Ensure agents-http (Lindle) default_tenant_id=${TENANT}"
if [[ -n "${AGENTS_SERVICE_URL:-}" && -n "${AGENTS_INTERNAL_SECRET:-}" ]]; then
  connect agents-http "$(jq -n \
    --arg url "$AGENTS_SERVICE_URL" \
    --arg secret "$AGENTS_INTERNAL_SECRET" \
    --arg tenant "$TENANT" \
    '{kind:"agents_http",id:"agents-http",base_url:$url,auth_secret:$secret,fleet_id:"procurement",default_tenant_id:$tenant}')"
else
  echo "WARN: AGENTS_SERVICE_URL unset — skipping Lindle connect" >&2
fi

echo "==> Connect pipeworx (OCDS sink; recipe id)"
connect pipeworx "$(jq -n \
  --arg url "${MCP_OPEN_CONTRACTING_URL:-https://gateway.pipeworx.io/open-contracting}" \
  --arg secret "${PIPEWORX_API_KEY:-anonymous}" \
  '{kind:"mcp",id:"pipeworx",base_url:$url,auth_secret:$secret,auth_style:"bearer",fleet_id:"procurement",for_agent:"agents-http"}')"

if [[ -n "${LINDLE_MCP_URL:-}" && -n "${MCP_SERVER_SECRET:-}" ]]; then
  echo "==> Connect lindle-mcp (optional graph source)"
  connect lindle-mcp "$(jq -n \
    --arg url "$LINDLE_MCP_URL" \
    --arg secret "$MCP_SERVER_SECRET" \
    '{kind:"mcp",id:"lindle-mcp",base_url:$url,auth_secret:$secret,auth_style:"mcp_secret",fleet_id:"procurement",for_agent:"agents-http"}')"
else
  echo "skip lindle-mcp (set LINDLE_MCP_URL + MCP_SERVER_SECRET for full capability.journey pull)"
fi

echo "==> Run capability.journey.basic for tenant=${TENANT}"
RESP=$(curl -sS -X POST "${COOP_URL}/a2a" "${AUTH[@]}" \
  -d "$(jq -n \
    --arg tenant "$TENANT" \
    '{
      jsonrpc:"2.0", id:"acme-basic", method:"message/send",
      params:{
        skill:"procurement.sequence",
        target_agent:"procurement-orchestrator",
        message:{
          role:"user",
          parts:[{
            kind:"data",
            data:{
              on:"capability.journey.basic",
              dry_run:false,
              data:{ tenant_id:$tenant, tenantId:$tenant, query:"procurement", limit:3 }
            }
          }]
        }
      }
    }')")
echo "$RESP" | jq '{
  status: .result.status,
  on: .result.artifact.data.on,
  dry_run: .result.artifact.data.dry_run,
  hops: [.result.artifact.data.hops[]? | {id, target_agent, skill, status}]
}'

if [[ "${DRY_RUN_FULL:-0}" == "1" ]]; then
  echo "==> Dry-run full capability.journey"
  curl -sS -X POST "${COOP_URL}/a2a" "${AUTH[@]}" \
    -d "$(jq -n \
      --arg tenant "$TENANT" \
      '{
        jsonrpc:"2.0", id:"acme-full-dry", method:"message/send",
        params:{
          skill:"procurement.sequence",
          target_agent:"procurement-orchestrator",
          message:{
            role:"user",
            parts:[{kind:"data", data:{ on:"capability.journey", dry_run:true, data:{ tenant_id:$tenant, tenantId:$tenant }}}]
          }
        }
      }')" | jq '{
        on: .result.artifact.data.on,
        hops: [.result.artifact.data.hops[]? | {id, target_agent, skill, status}]
      }'
fi

echo "done — fleet: ${COOP_URL}/fleets/procurement"
curl -sS "${COOP_URL}/fleets/procurement" -H "Authorization: Bearer ${KEY}" \
  | jq -c '{id, agents:[.agents[].id]}'
echo
