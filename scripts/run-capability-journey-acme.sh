#!/usr/bin/env bash
# Basic capability journey for tenant acme:
#   mcp-lindle: list-all-suppliers → renewal-impact-analysis →
#               supplier-concentration-analysis → top-risk-suppliers
#   pipeworx:   oc_coverage → oc_tender_search
#
# Prerequisites: coop-gateway up (COOP_PROCUREMENT_ORCHESTRATOR=1), fleet procurement,
# mcp-lindle already connected (secret in Redis) or set LINDLE_MCP_URL + MCP_SERVER_SECRET.
#   ./scripts/run-capability-journey-acme.sh
#
# Env (.env):
#   PIPEWORX_API_KEY                              optional Bearer
#   LINDLE_TENANT_ID=acme
#   LINDLE_MCP_URL / MCP_SERVER_SECRET            only if reconnecting mcp-lindle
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

echo "==> Connect pipeworx (OCDS sink)"
connect pipeworx "$(jq -n \
  --arg url "${MCP_OPEN_CONTRACTING_URL:-https://gateway.pipeworx.io/open-contracting}" \
  --arg secret "${PIPEWORX_API_KEY:-anonymous}" \
  '{kind:"mcp",id:"pipeworx",base_url:$url,auth_secret:$secret,auth_style:"bearer",fleet_id:"procurement",for_agent:"agents-http",skills:["oc_coverage","oc_tender_search","oc_recent","oc_process_history"]}')"

if [[ -n "${LINDLE_MCP_URL:-}" && -n "${MCP_SERVER_SECRET:-}" ]]; then
  echo "==> Reconnect mcp-lindle (graph source)"
  connect mcp-lindle "$(jq -n \
    --arg url "$LINDLE_MCP_URL" \
    --arg secret "$MCP_SERVER_SECRET" \
    --arg tenant "$TENANT" \
    '{kind:"mcp",id:"mcp-lindle",base_url:$url,auth_secret:$secret,auth_style:"mcp_secret",fleet_id:"procurement",for_agent:"agents-http",default_tenant_id:$tenant,skills:["list-all-suppliers","list-all-contracts","list-all-invoices","renewal-impact-analysis","supplier-concentration-analysis","top-risk-suppliers","supplier-lookup","vendor-risk-analysis","obligation-status-check","contract-dependency-lookup"]}')"
else
  echo "using existing mcp-lindle connection (set LINDLE_MCP_URL + MCP_SERVER_SECRET to reconnect)"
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
              data:{ tenant_id:$tenant, query:"procurement", limit:3 }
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
  # 1.discover (Exa) needs a caller-supplied query — scoped to that hop via `steps`.
  # Dry-run shows planned / planned_missing_agent / planned_unsupported_skill per hop.
  curl -sS -X POST "${COOP_URL}/a2a" "${AUTH[@]}" \
    -d "$(jq -n \
      --arg tenant "$TENANT" \
      --arg q "${DISCOVER_QUERY:-Open Contracting Data Standard overview}" \
      '{
        jsonrpc:"2.0", id:"acme-full-dry", method:"message/send",
        params:{
          skill:"procurement.sequence",
          target_agent:"procurement-orchestrator",
          message:{
            role:"user",
            parts:[{kind:"data", data:{
              on:"capability.journey", dry_run:true,
              data:{ tenant_id:$tenant },
              steps:{ "1.discover":{ query:$q, numResults:3 } }
            }}]
          }
        }
      }')" | jq '{
        on: .result.artifact.data.on,
        hops: [.result.artifact.data.hops[]? | {id, target_agent, skill, status, error}]
      }'
fi

echo "done — fleet: ${COOP_URL}/fleets/procurement"
curl -sS "${COOP_URL}/fleets/procurement" -H "Authorization: Bearer ${KEY}" \
  | jq -c '{id, agents:[.agents[].id]}'
echo
