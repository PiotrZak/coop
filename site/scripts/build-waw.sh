#!/usr/bin/env bash
# Rebuild coop_hub.network.json from HOCON when the agentify skill is vendored.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SKILL="$ROOT/../.vendor/agentic-web/skills/agentify-website"
OUT="$ROOT/public/coop_hub.network.json"

if [[ ! -f "$SKILL/scripts/build_network.mjs" ]]; then
  if [[ -f "$OUT" ]]; then
    echo "WAW: .vendor skill missing — keeping committed $OUT"
    exit 0
  fi
  echo "WAW: clone agentic-web skill into ../.vendor (see README) or commit network.json" >&2
  exit 1
fi

node "$SKILL/scripts/build_network.mjs" \
  "$ROOT/waw/coop_hub.hocon" \
  --manifest "$ROOT/public/agent-manifest.json" \
  --runtime "$ROOT/public/runtime" \
  --out "$OUT"
