#!/usr/bin/env bash
# Build the Coop promo site and sync to a public GCS bucket.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUCKET="${COOP_SITE_BUCKET:-coop-agentic-web}"
PROJECT="${COOP_SITE_PROJECT:-cognispace}"
PREFIX="${COOP_SITE_PREFIX:-}"

cd "$ROOT"

echo "==> Building site"
npm run build

DIST="$ROOT/dist"
if [[ ! -d "$DIST" ]]; then
  echo "dist/ missing after build" >&2
  exit 1
fi

DEST="gs://${BUCKET}/${PREFIX}"
DEST="${DEST%/}/"

echo "==> Ensuring bucket gs://${BUCKET} exists in ${PROJECT}"
if ! gcloud storage buckets describe "gs://${BUCKET}" --project="$PROJECT" >/dev/null 2>&1; then
  gcloud storage buckets create "gs://${BUCKET}" \
    --project="$PROJECT" \
    --location=US \
    --uniform-bucket-level-access
fi

echo "==> Public read (objectViewer for allUsers)"
gcloud storage buckets add-iam-policy-binding "gs://${BUCKET}" \
  --member=allUsers \
  --role=roles/storage.objectViewer \
  --quiet >/dev/null || true

echo "==> Website config (index.html)"
gcloud storage buckets update "gs://${BUCKET}" \
  --web-main-page-suffix=index.html \
  --web-error-page=index.html

echo "==> Sync ${DIST} → ${DEST}"
gcloud storage rsync "$DIST" "$DEST" --recursive --delete-unmatched-destination-objects

# Cache HTML short; assets longer
gcloud storage objects update "${DEST}index.html" --cache-control="public, max-age=60" || true
gcloud storage objects update "${DEST}.well-known/agent.json" \
  --content-type="application/json" \
  --cache-control="public, max-age=60" || true

# WAW MVP: CORS on public agent artifacts so peer browser runtimes can fetch them.
cors_json="$(mktemp)"
cat >"$cors_json" <<'EOF'
[
  {
    "origin": ["*"],
    "method": ["GET", "HEAD", "OPTIONS"],
    "responseHeader": ["Content-Type", "Access-Control-Allow-Origin"],
    "maxAgeSeconds": 3600
  }
]
EOF
gcloud storage buckets update "gs://${BUCKET}" --cors-file="$cors_json" --project="$PROJECT"
rm -f "$cors_json"

for obj in \
  agent-manifest.json \
  coop_hub.network.json \
  links.json \
  agent-mcp.json \
  .well-known/nsdeploy.json \
  .well-known/nsdeploy-agent.json
do
  gcloud storage objects update "${DEST}${obj}" \
    --content-type="application/json" \
    --cache-control="public, max-age=60" \
    --add-custom-metadata="Access-Control-Allow-Origin=*" 2>/dev/null || true
done

# Sandbox worker CSP (best-effort; GCS custom metadata is not HTTP CSP)
gcloud storage objects update "${DEST}runtime/sandbox-worker.js" \
  --cache-control="public, max-age=3600" || true

echo
echo "Deployed."
echo "  https://storage.googleapis.com/${BUCKET}/index.html"
echo "  https://storage.googleapis.com/${BUCKET}/agent-manifest.json"
echo "  https://storage.googleapis.com/${BUCKET}/coop_hub"
echo "  https://storage.googleapis.com/${BUCKET}/.well-known/agent.json"
echo "  http://${BUCKET}.storage.googleapis.com/"
