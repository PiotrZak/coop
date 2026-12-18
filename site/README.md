# Optional GCS mirror

**Canonical WAW + hub surface is `coop-gateway` itself** (`crates/coop-a2a/static/`),
served at the gateway origin (`/`, `/agent-manifest.json`, `/coop_hub`, …).

This `site/` folder is an optional static mirror for GCS / challenge hosting only.
Prefer running the gateway:

```bash
cargo run -p coop-a2a --bin coop-gateway
# open http://127.0.0.1:7090/
```
