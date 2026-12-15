# Deploy Coop (GCP Cloud Run)

Shape mirrors Lindle’s Artifact Registry + Cloud Run + GitHub Actions flow
(`.github/workflows/backend_prod.yml` / `backend_agents_prod.yml`).

**Do not copy Lindle Action secrets** — create Coop’s own GCP project (or SA) and secrets.

**TODO (checklist):** [TODO_DEVOPS.md](./TODO_DEVOPS.md) · **Index:** [TODO_ARCHITECTURE.md](./TODO_ARCHITECTURE.md) · [ENV.md](./ENV.md) · [PLAN_TEMPORAL.md](./PLAN_TEMPORAL.md)

## Components

| Piece | Local | GCP |
|-------|-------|-----|
| `coop-gateway` | compose `127.0.0.1:7090` | Cloud Run `coop-a2a` — `[PROD] Coop gateway` |
| Temporal server | compose `127.0.0.1:7233` | **Temporal Cloud** |
| Temporal UI | compose `127.0.0.1:8088` | Temporal Cloud UI |
| `temporal-worker` | compose | Cloud Run `coop-temporal-worker` — `[PROD] Coop Temporal worker` |
| Iris / Redis | compose Redis | Existing Redis Cloud (Nick) via Secret Manager |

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
printf '%s' '…'          | gcloud secrets versions add agents-internal-secret --data-file=-
printf '%s' '…'          | gcloud secrets versions add coop-api-key --data-file=-
printf '%s' '…'          | gcloud secrets versions add temporal-api-key --data-file=-
printf '%s' 'rediss://…' | gcloud secrets versions add coop-redis-url --data-file=-
printf '%s' '…kek…'      | gcloud secrets versions add coop-secrets-kek --data-file=-
```

## 2. GitHub repo settings

**Variables**

| Name | Example |
|------|---------|
| `GCP_PROJECT_ID` | your project id |
| `GAR_LOCATION` | `europe-central2` |
| `GCP_REGION` | `europe-central2` |
| `TEMPORAL_ADDRESS` | `NAMESPACE.ACCOUNT.tmprl.cloud:7233` (enables worker deploy) |
| `TEMPORAL_NAMESPACE` | Temporal Cloud namespace |
| `TEMPORAL_TASK_QUEUE` | `procurement` |
| `COOP_DRY_RUN` | `0` |
| (Lindle/MAS) | register post-deploy via `POST /agents/connect` — [ENV.md](./ENV.md) |

**Secrets (GitHub Actions)**

| Name | Purpose |
|------|---------|
| `GCP_SA_KEY` | Deployer SA JSON (preferred for `deploy.yml`) |
| `GCP_TF_SA_KEY` | Terraform SA JSON; also used as deploy auth fallback if `GCP_SA_KEY` is unset |
| `SLACK_DEPLOY_WEBHOOK_URL` | optional — **same** incoming webhook as Lindle prod deploys (Lindle Scout deploy channel; leads + deploy notifies) |

**Runtime secrets (GCP Secret Manager)** — Terraform creates shells (`Terraform/secrets.tf`); add versions with `gcloud secrets versions add`. `deploy.yml` mounts by id:

| Secret id | Env | Service |
|-----------|-----|---------|
| `coop-redis-url` | `COOP_REDIS_URL` | gateway |
| `coop-secrets-kek` | `COOP_SECRETS_KEK` | gateway |
| `agents-internal-secret` | `AGENTS_INTERNAL_SECRET` | gateway |
| `coop-api-key` | `COOP_API_KEY` | worker |
| `temporal-api-key` | `TEMPORAL_API_KEY` | worker |

Agents/Lindle is **not** locked in deploy env. After the gateway is up, register via `POST /agents/connect` (see [ENV.md](./ENV.md)). Optional Terraform `agents_service_url` remains a seed only. Full checklist: [TODO_DEVOPS.md](./TODO_DEVOPS.md).

## 3. CI / CD workflows

| Workflow | Trigger | Deploys |
|----------|---------|---------|
| `ci.yml` | PR / push `main` | fmt, clippy, test |
| `deploy.yml` | push / manual | `coop-a2a` + optional `coop-temporal-worker` (`TEMPORAL_ADDRESS`) |
| `dependabot.yml` | weekly | cargo / actions / docker / terraform |

Fleet/company required on Temporal start (`--fleet-id` / `--company`).

## 4. Local

```bash
./scripts/up.sh          # loopback ports only
./scripts/demo-draft.sh
```
