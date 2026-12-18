#!/usr/bin/env python3
"""Parse Coop A2A list-all-suppliers response → one JSON object per line."""
from __future__ import annotations

import json
import sys


def main() -> None:
    path = sys.argv[1]
    limit = int(sys.argv[2]) if len(sys.argv) > 2 else 50
    outer = json.load(open(path, encoding="utf-8"))
    text = None
    art = (outer.get("result") or {}).get("artifact") or {}
    data = art.get("data") or {}
    for part in data.get("content") or []:
        if part.get("type") == "text" and part.get("text"):
            text = part["text"]
            break
    if text is None and isinstance(data.get("structuredContent"), dict):
        text = data["structuredContent"].get("result")
    if not text:
        raise SystemExit("no Lindle supplier payload")
    inner = json.loads(text) if isinstance(text, str) else text
    rows = inner.get("data") or []
    n = 0
    for s in rows:
        if n >= limit:
            break
        name = (
            s.get("name") or s.get("supplier_name") or s.get("vendor_name") or ""
        ).strip()
        if not name:
            continue
        country = (s.get("country") or "XX").strip() or "XX"
        category = (s.get("industry") or s.get("category") or "general").strip() or "general"
        lid = (s.get("id") or s.get("supplier_id") or "").strip()
        print(json.dumps({"name": name, "country": country, "category": category, "lindle_id": lid}))
        n += 1


if __name__ == "__main__":
    main()
