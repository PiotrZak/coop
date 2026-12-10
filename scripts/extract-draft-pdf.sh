#!/usr/bin/env bash
# Extract MSA/DPA PDFs from a completed ContractPipeline workflow result.
# Usage: ./scripts/extract-draft-pdf.sh <workflow-id> [outdir]
set -euo pipefail

WID="${1:?workflow id required, e.g. proc:procurement:contract:ctr:live-1}"
OUT="${2:-./draft-pdfs}"
mkdir -p "$OUT"

ADDR="${TEMPORAL_ADDRESS:-localhost:7233}"
TMP="$(mktemp)"
trap 'rm -f "$TMP"' EXIT

docker compose exec -T temporal temporal workflow result \
  --address temporal:7233 --workflow-id "$WID" 2>/dev/null \
  >"$TMP" \
  || temporal workflow result --address "$ADDR" --workflow-id "$WID" >"$TMP"

python3 - "$TMP" "$OUT" <<'PY'
import base64, json, os, re, sys

path, out = sys.argv[1], sys.argv[2]
raw = open(path, encoding="utf-8").read().strip()
m = re.search(r"\{.*\}\s*$", raw, re.S)
if not m:
    print("no JSON result", file=sys.stderr)
    sys.exit(1)
data = json.loads(m.group(0))
if "Result" in data:
    data = data["Result"] if isinstance(data["Result"], dict) else json.loads(data["Result"])

n = 0
for hop in data.get("hops") or []:
    art = hop.get("artifact") or {}
    payload = art
    if isinstance(art, dict) and "artifact" in art and isinstance(art["artifact"], dict):
        payload = art["artifact"].get("data") or art["artifact"]
    if not isinstance(payload, dict):
        continue
    b64 = payload.get("draftPdfBase64")
    name = payload.get("draftPdfFileName") or f"{hop.get('skill', 'doc')}.pdf"
    if not b64:
        continue
    if any(sep in name for sep in ("/", "\\")) or name in (".", "..") or not name.strip():
        raise ValueError(f"draftPdfFileName must be a simple filename, got {name!r}")
    dest = os.path.join(out, name)
    with open(dest, "wb") as f:
        f.write(base64.b64decode(b64))
    print("wrote", dest)
    n += 1
if n == 0:
    print("no draftPdfBase64 in hops (redeploy Lindle Agents with PDF support?)", file=sys.stderr)
    sys.exit(2)
PY
