# Coop promo site (GCS)

Challenge / marketing UI for Coop. Deploy to `gs://coop-agentic-web`.

The **canonical WAW + hub** surface is still `coop-gateway`
(`crates/coop-a2a/static/` on the gateway origin). This folder is the separate
promo page for the bucket.

```bash
npm install
npm run build
npm run deploy   # → gs://coop-agentic-web (project cognispace)
```

| Variable | Default |
|----------|---------|
| `COOP_SITE_BUCKET` | `coop-agentic-web` |
| `COOP_SITE_PROJECT` | `cognispace` |

Public URLs after deploy:

- https://storage.googleapis.com/coop-agentic-web/index.html
- https://storage.googleapis.com/coop-agentic-web/.well-known/agent.json
