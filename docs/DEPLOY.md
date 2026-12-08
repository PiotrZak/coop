# Deploy Coop (GCP Cloud Run)

Shape mirrors Lindle’s Artifact Registry + Cloud Run + GitHub Actions flow
(`.github/workflows/backend_prod.yml` / `backend_agents_prod.yml`).

**Do not copy Lindle Action secrets** — create Coop’s own GCP project (or SA) and secrets.

## Components

| Piece | Local | GCP |
|-------|-------|-----|
| `coop-gateway` | compose `127.0.0.1:7090` | Cloud Run `coop-a2a` — `[PROD] Coop gateway` |
| Temporal server | compose `127.0.0.1:7233` | **Temporal Cloud** |
| Temporal UI | compose `127.0.0.1:8088` | Temporal Cloud UI |
| `temporal-worker` | compose | Cloud Run `coop-temporal-worker` — `[PROD] Coop Temporal worker` |
| Iris / Redis | optional | Redis Cloud (when Iris merged) |

## 1. GCP (once)

1. Create a GCP project (not Lindle’s unless intentional).
2. Apply Terraform:

```bash
cd Terraform
cp terraform.tfvars.example terraform.tfvars   # edit — gitignored
terraform init
terraform plan
terraform apply
```

Terraform creates (Lindle-shaped):

| File | Role |
|------|------|
| `apis.tf` | Enable Run / Artifact Registry / Secret Manager / IAM |
| `artifact_registry.tf` | Docker repo `coop-a2a` |
| `cloud_run.tf` | Gateway (+ optional Temporal worker) |
| `iam.tf` / `iam_saaccount.tf` | Deployer SA roles (no JSON keys in TF) |
| `secrets.tf` | Secret Manager shells + runtime SA accessor |

3. Create a JSON key for the deployer SA **out of band** → GitHub secret `GCP_SA_KEY`.
4. Add secret **versions** (values never in git):

```bash
printf '%s' '…' | gcloud secrets versions add agents-internal-secret --data-file=-
printf '%s' '…' | gcloud secrets versions add coop-api-key --data-file=-
```

## 2. GitHub repo settings

**Variables**

| Name | Example |
|------|---------|
| `GCP_PROJECT_ID` | your project id |
| `GAR_LOCATION` | `europe-central2` |
| `GCP_REGION` | `europe-central2` |
| `AGENTS_SERVICE_URL` | Lindle Agents Cloud Run URL (or resolve via `AGENTS_SERVICE_NAME`) |
| `AGENTS_SERVICE_NAME` | `lindle-backend-agents` (same project only) |
| `TEMPORAL_ADDRESS` | `NAMESPACE.ACCOUNT.tmprl.cloud:7233` (enables worker deploy) |
| `TEMPORAL_NAMESPACE` | Temporal Cloud namespace |
| `TEMPORAL_TASK_QUEUE` | `procurement` |
| `COOP_DRY_RUN` | `0` |
| `MAS_BASE_URL` / `COOP_MCP_URL` | optional |

**Secrets**

| Name | Purpose |
|------|---------|
| `GCP_SA_KEY` | Deployer SA JSON |
| `AGENTS_INTERNAL_SECRET` | Shared with Lindle Agents |
| `COOP_API_KEY` | Worker → gateway AuthN |
| `MAS_SECRET` / `MCP_SERVER_SECRET` | optional |
| `SLACK_DEPLOY_WEBHOOK_URL` | optional deploy notify (same pattern as Lindle) |
| `AGENTS_SERVICE_URL` | fallback if var + gcloud resolve fail |

## 3. CI / CD workflows

| Workflow | Trigger | Deploys |
|----------|---------|---------|
| `ci.yml` | PR / push `main` | fmt, clippy, test |
| `deploy.yml` | push / manual | `coop-a2a` + optional `coop-temporal-worker` (`TEMPORAL_ADDRESS`) |
| `dependabot.yml` | weekly | cargo / actions / docker / terraform |

Fleet/company defaults live in Rust (`COOP_FLEET_ID` / `COOP_COMPANY` = `procurement`) — not GitHub env.

## 4. Local

```bash
./scripts/up.sh          # loopback ports only
./scripts/demo-draft.sh
```
