#!/usr/bin/env bash
# Scale procurement MCP Cloud Run services to min-instances=0 (idle → no billable instances).
#
#   ./scripts/scale-procurement-mcp-zero.sh
#   SERVICES="mcp-zavora-proc" ./scripts/scale-procurement-mcp-zero.sh
#
# Restore later:
#   gcloud run services update SERVICE --project=cognispace --region=europe-central2 --min-instances=1
set -euo pipefail

PROJECT="${GCP_PROJECT:-cognispace}"
REGION="${GCP_REGION:-europe-central2}"
# Default: Zavora real backends (were min=1). Include enterprise stub if desired.
SERVICES="${SERVICES:-mcp-zavora-proc mcp-zavora-supplier}"

command -v gcloud >/dev/null || { echo "gcloud required" >&2; exit 1; }

for name in $SERVICES; do
  echo "→ ${name}: min-instances=0"
  gcloud run services update "$name" \
    --project="$PROJECT" \
    --region="$REGION" \
    --min-instances=0 \
    --quiet
done

echo "done — services can scale to zero when idle:"
for name in $SERVICES; do
  gcloud run services describe "$name" \
    --project="$PROJECT" \
    --region="$REGION" \
    --format='value(metadata.name,spec.template.metadata.annotations["autoscaling.knative.dev/minScale"],status.url)'
done
