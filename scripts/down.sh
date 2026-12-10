#!/usr/bin/env bash
# Stop Coop + Temporal stack.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

docker compose down "$@"
echo "Stack stopped."
