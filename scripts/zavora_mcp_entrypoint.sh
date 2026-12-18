#!/bin/sh
# Wrap Zavora stdio MCP (mcp-procurement | mcp-supplier) with mcp-proxy Streamable HTTP.
# Crates load ./mcp-server.toml from CWD — set --cwd accordingly.
set -eu

PORT="${PORT:-8080}"
BACKEND="${MCP_BACKEND:-procurement}"

case "$BACKEND" in
  procurement|mcp-procurement|mcp-zavora-proc)
    CMD="mcp-procurement"
    CWD="/opt/zavora/procurement"
    ;;
  supplier|mcp-supplier|mcp-zavora-supplier)
    CMD="mcp-supplier"
    CWD="/opt/zavora/supplier"
    ;;
  *)
    echo "unknown MCP_BACKEND=${BACKEND} (use procurement|supplier)" >&2
    exit 1
    ;;
esac

if [ ! -f "${CWD}/mcp-server.toml" ]; then
  echo "missing ${CWD}/mcp-server.toml" >&2
  exit 1
fi

# Host checks are required when binding 0.0.0.0. Cloud Run Host has no port.
# --stateless: Coop posts tools/call without mcp-session-id (see adapters/mcp).
# Stdio child stays warm; in-memory Zavora state survives across requests on one instance.
set -- --host=0.0.0.0 --port="$PORT" \
  --cwd="$CWD" \
  --stateless \
  --allowed-host "127.0.0.1:${PORT}" \
  --allowed-host "localhost:${PORT}" \
  --pass-environment \
  --allow-origin='*'

if [ -n "${ALLOWED_HOST:-}" ]; then
  set -- "$@" --allowed-host "$ALLOWED_HOST"
  set -- "$@" --allowed-host "${ALLOWED_HOST}:443"
fi

echo "[zavora-mcp] backend=${BACKEND} cmd=${CMD} cwd=${CWD} port=${PORT}"
exec mcp-proxy "$@" -- "$CMD"
