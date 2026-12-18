#!/usr/bin/env bash
# Push only the rows from one Lindle call into Zavora (not the whole tenant).
#
#   COOP_URL=https://coop-a2a-ukddwnxkhq-lm.a.run.app \
#   LINDLE_TENANT_ID=acme \
#   LINDLE_SKILL=top-risk-suppliers \
#   ./scripts/seed-zavora-from-lindle.sh
#
# LINDLE_SKILL: top-risk-suppliers (default) | list-all-suppliers | …
# Must return MCP JSON with data[] of supplier-like objects.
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
command -v python3 >/dev/null || { echo "python3 required" >&2; exit 1; }

COOP_URL="${COOP_URL:-http://127.0.0.1:7090}"
KEY="${COOP_API_KEY:-gateway-service-key}"
TENANT="${LINDLE_TENANT_ID:-acme}"
SKILL="${LINDLE_SKILL:-top-risk-suppliers}"
LIMIT="${SEED_LIMIT:-10}"
AUTH=( -H "Authorization: Bearer ${KEY}" -H "Content-Type: application/json" )

a2a() {
  local skill="$1" agent="$2" data_json="$3"
  curl -sS --max-time 90 -X POST "${COOP_URL}/a2a" "${AUTH[@]}" \
    -d "$(jq -n \
      --arg skill "$skill" \
      --arg agent "$agent" \
      --argjson data "$data_json" \
      '{jsonrpc:"2.0",id:"seed",method:"message/send",params:{skill:$skill,target_agent:$agent,message:{role:"user",parts:[{kind:"data",data:$data}]}}}')"
}

echo "==> Lindle skill=${SKILL} tenant=${TENANT} (limit=${LIMIT})"
LINDLE_JSON=$(a2a "$SKILL" "mcp-lindle" "$(jq -n --arg t "$TENANT" --argjson n "$LIMIT" '{tenant_id:$t, limit:$n}')")
echo "$LINDLE_JSON" | jq -e '.result.status=="completed"' >/dev/null \
  || { echo "$LINDLE_JSON" | jq .; echo "Lindle call failed" >&2; exit 1; }

TMP_LINDLE=$(mktemp)
TMP_ROWS=$(mktemp)
trap 'rm -f "$TMP_LINDLE" "$TMP_ROWS"' EXIT
printf '%s' "$LINDLE_JSON" >"$TMP_LINDLE"
python3 "$ROOT/scripts/lindle_suppliers_to_rows.py" "$TMP_LINDLE" "$LIMIT" >"$TMP_ROWS"
COUNT=$(wc -l <"$TMP_ROWS" | tr -d ' ')
echo "→ ${COUNT} row(s) from this call only"
[[ "$COUNT" -gt 0 ]] || { echo "no supplier rows in ${SKILL} response" >&2; exit 1; }

ok_proc=0
ok_sup=0
while IFS= read -r row; do
  [[ -n "$row" ]] || continue
  name=$(jq -r .name <<<"$row")
  country=$(jq -r .country <<<"$row")
  category=$(jq -r .category <<<"$row")
  lid=$(jq -r .lindle_id <<<"$row")
  echo "→ push ${name} (${lid})"

  proc_args=$(jq -n \
    --arg name "$name" --arg country "$country" --arg category "$category" \
    '{name:$name,country:$country,category:$category,payment_terms:"net30"}')
  resp=$(a2a "supplier_create" "mcp-zavora-proc" "$proc_args")
  if echo "$resp" | jq -e '.result.status=="completed"' >/dev/null 2>&1; then
    ok_proc=$((ok_proc + 1))
  else
    echo "  warn mcp-zavora-proc: $(echo "$resp" | jq -c '.error // .result // .')"
  fi

  sup_args=$(jq -n \
    --arg name "$name" --arg country "$country" --arg category "$category" \
    '{name:$name,country:$country,category:$category,lead_time_days:14,actor:"lindle"}')
  resp=$(a2a "create_supplier" "mcp-zavora-supplier" "$sup_args")
  if echo "$resp" | jq -e '.result.status=="completed"' >/dev/null 2>&1; then
    ok_sup=$((ok_sup + 1))
  else
    echo "  warn mcp-zavora-supplier: $(echo "$resp" | jq -c '.error // .result // .')"
  fi
done <"$TMP_ROWS"

echo "done — pushed proc=${ok_proc} supplier=${ok_sup} from Lindle call ${SKILL} only"
echo "note: sandbox copy; Lindle remains SoT. Re-run after Zavora restart."
