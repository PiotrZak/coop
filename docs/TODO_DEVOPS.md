# TODO — DevOps (prod shape)

**Status:** scaffolding present; prod cutover not done  
**Runbook:** [DEPLOY.md](./DEPLOY.md) · **Env:** [ENV.md](./ENV.md)  
**Workstream index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) (workstream #5; pair with Platform)

Local `docker compose` / `./scripts/up.sh` = demos. Prod = **GCP Cloud Run** (`coop-a2a` + `coop-temporal-worker`) + **Temporal Cloud** + **Redis Cloud** (Iris). Use Coop’s own GCP project/secrets — do not copy Lindle Action secrets.

| Piece | Local | Prod target |
|-------|-------|-------------|
| `coop-gateway` | compose `:7090` | Cloud Run `coop-a2a` |
| Temporal | compose Postgres + server + UI | **Temporal Cloud** |
| `temporal-worker` | compose | Cloud Run `coop-temporal-worker` |
| Iris / Redis | compose Redis | Redis Cloud (`rediss://` + `COOP_REQUIRE_REDIS=1`) |

## Diagram

```mermaid
flowchart TB
  GHA[GitHub Actions ci + deploy] --> GAR[Artifact Registry]
  GAR --> CR[Cloud Run gateway]
  GAR --> TW[Cloud Run temporal-worker]
  TW --> TC[Temporal Cloud]
  TW --> CR
  CR --> Redis[(Redis Cloud Iris)]
```

## Checklist

- [ ] Terraform apply in Coop GCP project; Artifact Registry `coop-a2a` + Cloud Run services
- [ ] GitHub Variables + Secrets filled (not Lindle’s); first successful `deploy.yml` to Cloud Run
- [ ] Temporal Cloud namespace + `TEMPORAL_ADDRESS` / `TEMPORAL_NAMESPACE` / task queue; worker deploys and polls
- [ ] Redis Cloud for Iris; `COOP_REQUIRE_REDIS=1` on gateway; secrets via Secret Manager
- [ ] Post-deploy smoke: `GET /.well-known/agent.json`, `GET /whoami`, `POST /agents/connect` for Lindle (and optional MAS/MCP)
- [ ] Dependabot stays on; optional Slack deploy webhook
- [ ] Document prod vs local in README spine (link [DEPLOY.md](./DEPLOY.md))

## Non-goals

- No prod dependency on local compose Postgres / Temporal server
- No Lindle GCP SA keys or Action secrets in this repo
