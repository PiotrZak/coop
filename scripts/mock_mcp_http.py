#!/usr/bin/env python3
"""Minimal Streamable-HTTP MCP stand-in for local Coop bridges.

Serves POST /mcp/ and /mcp with JSON-RPC initialize + tools/call.
Used by docker-compose.procurement-mcp.yml until real stdio→HTTP proxies are wired.
"""
from __future__ import annotations

import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


PORT = int(os.environ.get("PORT", "8080"))
NAME = os.environ.get("MOCK_MCP_NAME", "mock-mcp")


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt: str, *args) -> None:
        print(f"[{NAME}] " + (fmt % args))

    def _read_json(self):
        n = int(self.headers.get("Content-Length", "0") or 0)
        raw = self.rfile.read(n) if n else b"{}"
        try:
            return json.loads(raw.decode() or "{}")
        except json.JSONDecodeError:
            return {}

    def _write_json(self, code: int, body: dict) -> None:
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:  # noqa: N802
        if self.path.rstrip("/") in ("", "/health", "/mcp"):
            self._write_json(200, {"ok": True, "name": NAME})
            return
        self._write_json(404, {"error": "not_found"})

    def do_POST(self) -> None:  # noqa: N802
        path = self.path.split("?", 1)[0].rstrip("/") or "/"
        if path not in ("/mcp",):
            self._write_json(404, {"error": "not_found", "path": self.path})
            return
        body = self._read_json()
        method = body.get("method") or ""
        req_id = body.get("id", 1)
        if method == "initialize":
            result = {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "serverInfo": {"name": NAME, "version": "0"},
            }
        elif method == "tools/list":
            # Stand-in catalog so connect can discover tools without a handwritten Coop list.
            result = {
                "tools": [
                    {"name": n, "inputSchema": {"type": "object", "properties": {}}}
                    for n in (
                        "oc_coverage",
                        "oc_tender_search",
                        "oc_recent",
                        "search_policy",
                        "assess_supplier_risk",
                        "spend_by_category",
                        "generate_rfq",
                        "supplier_list",
                        "spend_analysis",
                        "rfq_create",
                        "list_suppliers",
                        "find_item_sources",
                        "scorecard",
                        "get_supplier",
                    )
                ]
            }
        elif method == "tools/call":
            name = (body.get("params") or {}).get("name") or "unknown"
            # Explicit stub marker so Coop can set hop status:stubbed (not ok).
            stub = json.dumps({"stub": True, "server": NAME, "tool": name})
            result = {"content": [{"type": "text", "text": stub}]}
        else:
            result = {"ok": True, "method": method, "server": NAME}
        self._write_json(200, {"jsonrpc": "2.0", "id": req_id, "result": result})


def main() -> None:
    server = ThreadingHTTPServer(("0.0.0.0", PORT), Handler)
    print(f"[{NAME}] listening on 0.0.0.0:{PORT}/mcp/")
    server.serve_forever()


if __name__ == "__main__":
    main()
