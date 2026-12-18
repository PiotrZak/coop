# Coop promo site + WAW MVP publish

Developer-facing landing page for Coop (Open Agentic Web Challenge), plus a
Worldwide Agentic Web MVP Profile 0.3 publication bundle:

| Artifact | Path |
|----------|------|
| Manifest | `public/agent-manifest.json` |
| Network | `public/coop_hub.network.json` (from `waw/coop_hub.hocon`) |
| Links | `public/links.json` |
| Runtime | `public/runtime/` (agentify-website / nsdeploy browser runtime) |
| Discovery | `public/.well-known/nsdeploy.json` |
| A2A card | `public/.well-known/agent.json` |

```bash
# First time: vendor the agentify skill (for rebuilds)
git clone --depth 1 --filter=blob:none --sparse \
  https://github.com/cognizant-ai-labs/agentic-web.git ../.vendor/agentic-web
( cd ../.vendor/agentic-web && git sparse-checkout set skills/agentify-website )

npm install
npm run build:waw   # HOCON → network.json + discovery files
npm run dev         # local
npm run build
npm run deploy      # → gs://coop-agentic-web (project cognispace)
```

Env overrides for deploy:

| Variable | Default |
|----------|---------|
| `COOP_SITE_BUCKET` | `coop-agentic-web` |
| `COOP_SITE_PROJECT` | `cognispace` |

Public URLs after deploy:

- https://storage.googleapis.com/coop-agentic-web/index.html
- https://storage.googleapis.com/coop-agentic-web/agent-manifest.json
- Network URL for peers: `…/coop_hub` (site base + network name)
- https://storage.googleapis.com/coop-agentic-web/.well-known/agent.json

The assistant runs in the visitor browser (BYOK). The Rust Coop gateway remains the
authenticated hosted A2A/MCP bridge — an extension the MVP spec allows alongside portable
browser networks.
