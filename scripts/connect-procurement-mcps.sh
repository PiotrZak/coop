#!/usr/bin/env bash
# Connect procurement MCPs (+ optional Lindle smoke) to local Coop.
# Requires: coop-gateway up, COOP_DEV_ASSURANCE_RELAX=1 for SharedSecret Service.
#
# Always connects Pipeworx Open Contracting (hosted HTTP).
# Bridged MCPs connect only when their URL env is set.
#
#   export COOP_URL=http://127.0.0.1:7090
#   export PIPEWORX_API_KEY=…          # optional
# When coop-gateway runs in Docker, use compose DNS (not 127.0.0.1):
#   export MCP_ENTERPRISE_PROC_URL=http://mcp-enterprise-proc:8080
#   export MCP_ZAVORA_PROC_URL=http://mcp-zavora-proc:8080
#   export MCP_ZAVORA_SUPPLIER_URL=http://mcp-zavora-supplier:8080
# Host-only gateway: http://127.0.0.1:7801 etc.
#   ./scripts/connect-procurement-mcps.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
if [[ -f "${ROOT}/.env" ]]; then
  set -a
  # shellcheck disable=SC1091
  source "${ROOT}/.env"
  set +a
fi

COOP_URL="${COOP_URL:-http://127.0.0.1:7090}"
KEY="${COOP_API_KEY:-gateway-service-key}"
FOR_AGENT="${MCP_FOR_AGENT:-agents-http}"
TENANT="${LINDLE_TENANT_ID:-acme}"
AUTH=( -H "Authorization: Bearer ${KEY}" -H "Content-Type: application/json" )

connect_mcp() {
  # 6th arg (optional): for_agent override; pass "" to omit it (e.g. Exa).
  local id="$1" url="$2" style="$3" skills_json="$4" secret="${5-anonymous}" for_agent="${6-$FOR_AGENT}"
  echo "→ connect ${id} @ ${url} (auth_style=${style}, for_agent=${for_agent:-none})"
  curl -sS -X POST "${COOP_URL}/agents/connect" "${AUTH[@]}" \
    -d "$(jq -n \
      --arg id "$id" \
      --arg url "$url" \
      --arg style "$style" \
      --arg secret "$secret" \
      --arg for_agent "$for_agent" \
      --argjson skills "$skills_json" \
      '{kind:"mcp",id:$id,base_url:$url,auth_secret:$secret,auth_style:$style,fleet_id:"procurement",for_agent:$for_agent,skills:$skills}')"
  echo
}

smoke_a2a() {
  local id="$1" skill="$2" data_json="${3:-"{}"}"
  echo "→ a2a ${id} / ${skill}"
  curl -sS -X POST "${COOP_URL}/a2a" "${AUTH[@]}" \
    -d "$(jq -n \
      --arg id "$id" \
      --arg skill "$skill" \
      --argjson data "$data_json" \
      '{jsonrpc:"2.0",id:"smoke",method:"message/send",params:{skill:$skill,target_agent:$id,message:{role:"user",parts:[{kind:"data",data:$data}]}}}')"
  echo
}

command -v jq >/dev/null || { echo "jq required"; exit 1; }

# Recipe id: pipeworx — skills passed explicitly (stored in Redis on connect).
PIPEWORX_URL="${MCP_OPEN_CONTRACTING_URL:-https://gateway.pipeworx.io/open-contracting}"
PIPEWORX_SKILLS='["oc_coverage","oc_tender_search","oc_recent","oc_process_history"]'
connect_mcp "pipeworx" "$PIPEWORX_URL" "bearer" "$PIPEWORX_SKILLS" "${PIPEWORX_API_KEY:-anonymous}"
smoke_a2a "pipeworx" "oc_coverage"

# Exa web search/fetch — keyless works (free rate limit); EXA_API_KEY = Bearer for real limits.
# Backs capability.journey `1.discover`. No for_agent (not a Lindle-support MCP).
EXA_URL="${EXA_MCP_URL:-https://mcp.exa.ai/mcp}"
connect_mcp "exa" "$EXA_URL" "bearer" '["web_search_exa","web_fetch_exa"]' "${EXA_API_KEY:-}" ""
smoke_a2a "exa" "web_search_exa" '{"query":"Open Contracting Data Standard overview","numResults":1}'

if [[ -n "${MCP_ENTERPRISE_PROC_URL:-}" ]]; then
  connect_mcp "mcp-enterprise-proc" "$MCP_ENTERPRISE_PROC_URL" "mcp_secret" \
    '["search_policy","assess_supplier_risk","check_budget_availability","generate_rfq","spend_by_category"]' \
    "${MCP_ENTERPRISE_PROC_SECRET:-dev-key}"
  smoke_a2a "mcp-enterprise-proc" "search_policy"
else
  echo "skip mcp-enterprise-proc (set MCP_ENTERPRISE_PROC_URL)"
fi

if [[ -n "${MCP_ZAVORA_PROC_URL:-}" ]]; then
  connect_mcp "mcp-zavora-proc" "$MCP_ZAVORA_PROC_URL" "bearer" \
    '["supplier_list","supplier_get","rfq_create","spend_analysis"]' \
    "${MCP_ZAVORA_PROC_SECRET:-anonymous}"
  smoke_a2a "mcp-zavora-proc" "supplier_list"
else
  echo "skip mcp-zavora-proc (set MCP_ZAVORA_PROC_URL)"
fi

if [[ -n "${MCP_ZAVORA_SUPPLIER_URL:-}" ]]; then
  connect_mcp "mcp-zavora-supplier" "$MCP_ZAVORA_SUPPLIER_URL" "bearer" \
    '["list_suppliers","get_supplier","find_item_sources","scorecard"]' \
    "${MCP_ZAVORA_SUPPLIER_SECRET:-anonymous}"
  smoke_a2a "mcp-zavora-supplier" "list_suppliers"
else
  echo "skip mcp-zavora-supplier (set MCP_ZAVORA_SUPPLIER_URL)"
fi

if curl -fsS "${COOP_URL}/fleets/procurement" -H "Authorization: Bearer ${KEY}" \
  | jq -e '.agents[]? | select(.id=="agents-http")' >/dev/null 2>&1; then
  echo "→ Lindle read tenant_profile.read for tenant=${TENANT}"
  smoke_a2a "agents-http" "tenant_profile.read" "$(jq -n --arg t "$TENANT" '{tenantId:$t}')"
else
  echo "skip Lindle smoke (agents-http not on fleet)"
fi

echo "done — GET ${COOP_URL}/fleets/procurement"
curl -sS "${COOP_URL}/fleets/procurement" -H "Authorization: Bearer ${KEY}"
echo
