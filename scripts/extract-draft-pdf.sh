#!/usr/bin/env bash
# Extract MSA/DPA PDFs from a completed ContractPipeline workflow result.
# Usage: ./scripts/extract-draft-pdf.sh <workflow-id> [outdir]
set -euo pipefail

WID="${1:?workflow id required, e.g. proc:procurement:contract:ctr:live-1}"
OUT="${2:-./draft-pdfs}"
mkdir -p "$OUT"

ADDR="${TEMPORAL_ADDRESS:-localhost:7233}"
JSON=$(docker compose exec -T temporal temporal workflow result \
  --address temporal:7233 --workflow-id "$WID" 2>/dev/null \
  || temporal workflow result --address "$ADDR" --workflow-id "$WID")

python3 - <<PY
import json, base64, re, sys
raw = """${JSON}""".strip()
# CLI may print a "Results:" header — take last JSON object
m = re.search(r"\{.*\}\s*$", raw, re.S)
if not m:
    print("no JSON result", file=sys.stderr)
    sys.exit(1)
data = json.loads(m.group(0))
# temporal CLI sometimes wraps
if "Result" in data:
    data = data["Result"] if isinstance(data["Result"], dict) else json.loads(data["Result"])
out = "${OUT}"
n = 0
for hop in data.get("hops") or []:
    art = hop.get("artifact") or {}
    # nested Coop task shape: artifact.artifact.data
    payload = art
    if isinstance(art, dict) and "artifact" in art and isinstance(art["artifact"], dict):
        payload = art["artifact"].get("data") or art["artifact"]
    if not isinstance(payload, dict):
        continue
    b64 = payload.get("draftPdfBase64")
    name = payload.get("draftPdfFileName") or f"{hop.get('skill','doc')}.pdf"
    if b64:
        path = f"{out}/{name}"
        open(path, "wb").write(base64.b64decode(b64))
        print("wrote", path)
        n += 1
if n == 0:
    print("no draftPdfBase64 in hops (redeploy Lindle Agents with PDF support?)", file=sys.stderr)
    sys.exit(2)
PY
