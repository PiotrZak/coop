# TODO — DevOps (full production deploy)

**Status:** full prod cutover not done — GCP + Temporal Cloud + existing Redis Cloud
**Runbook:** [DEPLOY.md](./DEPLOY.md) · **Env:** [ENV.md](./ENV.md) · **Store:** [STORE.md](./STORE.md)
**Workstream index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) (workstream #5; pair with Platform)

**Prod target (required):** GCP **Cloud Run** gateway + worker · **Temporal Cloud** (no compose Temporal) · **Redis Cloud already provisioned** (Iris — get access from **Nick**) · Lindle Agents via runtime `POST /agents/connect`. Coop’s own GCP project and secrets — do not copy Lindle Action secrets.

Local `docker compose` / `./scripts/up.sh` stays for demos only. It is not the prod topology.

| Piece | Demo (local) | Full production |
|-------|--------------|-----------------|
| `coop-gateway` | compose `:7090` | Cloud Run `coop-a2a` |
| Temporal | compose server + UI | **Temporal Cloud** only |
| `temporal-worker` | compose | Cloud Run `coop-temporal-worker` (polls Temporal Cloud) |
| Iris / Redis | compose Redis | **Existing Redis Cloud** (`rediss://` + `COOP_REQUIRE_REDIS=1`) — coordinate with Nick |
| Lindle Agents | local `:8080` | Prod Agents URL after deploy (`/agents/connect`) |

## Tooling

| Layer | Tool |
|-------|------|
| GCP (APIs, Artifact Registry, Cloud Run, IAM, Secret Manager) | **Terraform** (`Terraform/`) |
| Build + deploy images | **GitHub Actions** (`deploy.yml`) — mounts SM secrets by id |
| Temporal namespace + worker API key | **Temporal Cloud** → Secret Manager `temporal-api-key` |
| Redis Iris URL + ACL | **Nick** → Secret Manager `coop-redis-url` (+ `coop-secrets-kek`) |
| Agent registry after gateway is up | `POST /agents/connect` ([ENV.md](./ENV.md)) |

Ansible is **not** the prod path. Terraform creates Secret Manager **shells** + Cloud Run mounts; you add **versions** with `gcloud` (never commit values).

### Secret Manager inventory (Terraform)

| Secret id | Mounted as | Service |
|-----------|------------|---------|
| `coop-redis-url` | `COOP_REDIS_URL` | gateway (+ `COOP_REQUIRE_REDIS=1`) |
| `coop-secrets-kek` | `COOP_SECRETS_KEK` | gateway |
| `agents-internal-secret` | `AGENTS_INTERNAL_SECRET` | gateway |
| `coop-api-key` | `COOP_API_KEY` | temporal-worker |
| `temporal-api-key` | `TEMPORAL_API_KEY` | temporal-worker |
| `mas-secret` / `mcp-server-secret` | optional | gateway (only if ids set in tfvars) |

```bash
# After terraform apply — fill versions (examples):
printf '%s' 'rediss://…' | gcloud secrets versions add coop-redis-url --data-file=-
printf '%s' '…kek…'     | gcloud secrets versions add coop-secrets-kek --data-file=-
printf '%s' '…'          | gcloud secrets versions add agents-internal-secret --data-file=-
printf '%s' '…'          | gcloud secrets versions add coop-api-key --data-file=-
printf '%s' '…'          | gcloud secrets versions add temporal-api-key --data-file=-
```

GitHub still needs `GCP_SA_KEY` (deployer) and optional `SLACK_DEPLOY_WEBHOOK_URL` (**copy the same value as Lindle** → Lindle Scout deploy/lead channel). Runtime app secrets should not be duplicated as GitHub Actions secrets once SM is filled.

```bash
# One-time — Coop repo (paste webhook when prompted; do not commit)
gh secret set SLACK_DEPLOY_WEBHOOK_URL -R PiotrZak/coop
```

**Note:** Rust worker must read `TEMPORAL_API_KEY` for Temporal Cloud auth ([TODO_TEMPORAL.md](./TODO_TEMPORAL.md)) — SM mount is ready; client wiring may still be pending.

## Diagram

```mermaid
flowchart TB
  subgraph once [Once — people + SaaS]
    Nick[Nick — Redis Cloud URL / ACL]
    TC[Temporal Cloud — namespace + API key]
    TF[Terraform — GCP + SM shells]
  end

  subgraph gcp [GCP — Coop project]
    SM[Secret Manager versions]
    GAR[Artifact Registry]
    GW[Cloud Run coop-a2a]
    TW[Cloud Run coop-temporal-worker]
  end

  subgraph runtime [Runtime]
    Iris[(Redis Cloud Iris)]
    AG[Lindle Backend.Agents]
  end

  Nick -->|"coop-redis-url + kek"| SM
  TC -->|"temporal-api-key"| SM
  TF --> GAR
  TF --> SM
  TF --> GW
  TF --> TW
  GHA[GitHub Actions] --> GAR
  GAR --> GW
  GAR --> TW
  SM --> GW
  SM --> TW
  TW -->|"poll (API-key auth wiring pending)"| TC
  TW -->|"/a2a COOP_API_KEY"| GW
  GW -->|"COOP_REQUIRE_REDIS=1"| Iris
  GW -->|"agents-http"| AG
  UI[Caller / PrePilot / fleet APIs] --> GW
```

```mermaid
flowchart LR
  A[1 GCP Terraform + GitHub] --> B[2 Temporal Cloud]
  B --> C[3 Redis from Nick into SM]
  C --> D[4 deploy.yml gateway + worker]
  D --> E[5 agents/connect + smoke]
```

## Checklist — full deployment

### 1. GCP resources (Terraform)

- [ ] Coop GCP project ready
- [ ] `Terraform/`: fill `terraform.tfvars` → `init` / `plan` / `apply`
- [ ] Artifact Registry `coop-a2a`
- [ ] Cloud Run `coop-a2a` + `coop-temporal-worker` (`deploy_temporal_worker = true`)
- [ ] Deployer SA → GitHub secret `GCP_SA_KEY`
- [ ] Secret Manager shells created; add **versions** (table above)
- [ ] GitHub vars: `GCP_PROJECT_ID`, `GAR_LOCATION`, `GCP_REGION`
- [ ] GitHub Variables + Secrets filled (not Lindle’s); first successful `deploy.yml` (gateway-only deployment is sufficient)

### 2. Temporal Cloud (required)

Official agent quickstart: [cloud-setup.md](https://cloud.temporal.io/quickstart/cloud-setup.md) · runbook steps in [DEPLOY.md](./DEPLOY.md#temporal-cloud-once)

- [ ] Account at [temporal.io/get-cloud](https://temporal.io/get-cloud); CLI `temporal cloud` ≥ 0.2.0 (`brew install temporalio/brew/temporal-cloud`)
- [ ] `temporal cloud login` + `whoami`; pick region (prefer `gcp-europe-west3` near Coop `europe-central2`)
- [ ] Namespace with API-key auth (`quickstartai-…` or Coop-named); record full handle `NAME.ACCOUNT`
- [ ] Long-lived API key for the worker (not the 24h quickstart key) → Secret Manager / GitHub `TEMPORAL_API_KEY`
- [ ] GitHub vars: `TEMPORAL_ADDRESS`=`HANDLE.tmprl.cloud:7233`, `TEMPORAL_NAMESPACE`=`HANDLE`, `TEMPORAL_TASK_QUEUE`=`procurement`
- [ ] Add the API key version with `gcloud secrets versions add temporal-api-key`; the Rust client still needs API-key auth wiring ([TODO_TEMPORAL.md](./TODO_TEMPORAL.md))
- [ ] Enable worker in Terraform (`deploy_temporal_worker`) + redeploy; confirm Cloud Run worker polls
- [ ] Start a workflow from UI or API

### 3. Redis Cloud (existing — Nick)

Do **not** stand up a new Redis for prod. Use the cloud instance Nick already runs.

- [ ] Reach **Nick** for: `rediss://` URL, DB index, username/password or ACL, network allow (Cloud Run egress / IP if needed)
- [ ] `gcloud secrets versions add coop-redis-url` + `coop-secrets-kek`
- [ ] Gateway: `COOP_REQUIRE_REDIS=1` + SM mounts (Terraform / `deploy.yml`)
- [ ] After first boot: agents/fleets seed or reconcile; card shows live skills (`prepilot.*`, `onboarding.provision`)

### 4. Ship gateway + worker

- [ ] `deploy.yml` on `main` builds both images and deploys Cloud Run (SM mounts, not plaintext secrets)
- [ ] Gateway healthy: `GET /.well-known/agent.json`, `GET /whoami`
- [ ] Worker logs: Temporal Cloud poll OK (not local `:7233`)

### 5. Lindle + smoke

- [ ] Prod Lindle Agents reachable from Cloud Run
- [ ] `POST /agents/connect` for `agents-http` (and optional MCP/MAS)
- [ ] Align `AGENTS_INTERNAL_SECRET` versions with Lindle
- [ ] Smoke: fleet start (e.g. PrePilot / ContractPipeline) end-to-end
- [ ] `SLACK_DEPLOY_WEBHOOK_URL` on **PiotrZak/coop** (same as Lindle) so deploy notifies hit Lindle Scout; Dependabot stays on
- [ ] README links [DEPLOY.md](./DEPLOY.md) for prod vs local

## Non-goals

- No prod Temporal from docker compose
- No new Redis Cloud DB if Nick’s instance can be shared (confirm quotas / key prefix with him)
- No Lindle GCP SA keys or Action secrets in this repo
- No money-transfer sample as a Coop deliverable (quickstart sample is optional connectivity proof only)
- No Ansible as duplicate Terraform for Cloud Run / IAM
- No baking Lindle base URL into the gateway image as the only connect path
- No secret **values** in `terraform.tfvars` or GitHub Actions env (ids + SM versions only)
