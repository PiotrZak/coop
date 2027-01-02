# Operations, Environment & Deploy

Covers **environment variables**, **runtime backend connect**, **health probes**, **local vs GCP Cloud Run + Temporal Cloud + Redis Cloud**, **Terraform**, **Secret Manager**, and **CI/CD**.

---

## 1. Environment Variables

### Store & Identity

| Variable | Default | Purpose |
|----------|---------|---------|
| `COOP_REDIS_URL` / `REDIS_URL` | unset | `redis://127.0.0.1:6379/0` (local) or `rediss://…` (Cloud) |
| `COOP_SECRETS_KEK` | unset | Encrypts outbound agent secrets in Redis |
| `COOP_REQUIRE_REDIS` | off | `1` in prod — refuse in-memory fallback |
| `COOP_RESULT_TTL_SECS` | unset | Optional TTL (seconds) on `coop:result:*` hashes |
| `COOP_OIDC_*` / `COOP_MTLS_PROXY_HEADERS` | off | JWT / mTLS AuthN (raises assurance, not permissions) |
| `COOP_DEV_ASSURANCE_RELAX` | off | **Local only** (`1`): SharedSecret Service/Admin may satisfy High mins |
| `COOP_DEV_OPEN_FLEETS` | off | **Local only** (`1`): allow A2A when no fleets loaded |
| `COOP_ALLOW_IMPLICIT_FLEET_CREATE` | on (`1`) | `0` requires `POST /fleets` before connect-join |
| `COOP_ALLOW_DIRECT_TEMPORAL` | off | `1` break-glass only — allows `coop-temporal-start`/`signal` CLIs |

Empty Redis seeds demo Identity principals only (`admin-demo-key`, `gateway-service-key`, `operator-demo-key`, `reader-demo-key`).

### Hub, Temporal & MCP

| Variable | Default | Purpose |
|----------|---------|---------|
| `COOP_PROCUREMENT_ORCHESTRATOR` | **off** | `1` enables demo `procurement.sequence` |
| `TEMPORAL_ADDRESS` | `localhost:7233` | Prod Cloud: `HANDLE.tmprl.cloud:7233` |
| `TEMPORAL_NAMESPACE` | `default` | Prod Cloud: full `HANDLE` |
| `TEMPORAL_API_KEY` | unset | **Prod Cloud only** — TLS + Bearer |
| `TEMPORAL_TASK_QUEUE` | `procurement` | Worker & workflow task queue |
| `PIPEWORX_API_KEY` | unset | Optional Bearer for Pipeworx OCDS MCP (anonymous OK) |
| `MCP_ENTERPRISE_PROC_URL` / `MCP_ZAVORA_PROC_URL` / `MCP_ZAVORA_SUPPLIER_URL` | unset | Full bridge MCP endpoint URLs for `scripts/connect-procurement-mcps.sh` (for example `http://mcp-enterprise-proc:8080/mcp/`) |
| `EXA_MCP_URL` | `https://mcp.exa.ai/mcp` | Connect-time only — `base_url` for `POST /agents/connect` `id=exa`. Not read at gateway boot. |
| `EXA_API_KEY` | unset | Optional Bearer secret for Exa connect. Empty means keyless search/fetch. Do not send the placeholder `anonymous` — Exa answers 401. |
| `LANGFUSE_SECRET_KEY` | unset | Optional Langfuse v4 OTEL export; required to enable |
| `LANGFUSE_PROJECT_ID` or `LANGFUSE_PUBLIC_KEY` | unset | Langfuse project id; required with the secret key |
| `LANGFUSE_BASE_URL` | `https://cloud.langfuse.com` | Optional Langfuse host override |

When enabled, Coop traces A2A, MCP, and procurement hops. HTTP responses with status **401** or **403** also produce `http.authorization_denied` spans containing the method, matched route template, and status code; raw request paths, headers, and bodies are not included. Other HTTP responses do not produce these denial spans. Credentials are never stored in the repository.

**Deprecated (ignored with warning):** `AGENTS_SERVICE_URL`, `AGENTS_INTERNAL_SECRET`, `MAS_BASE_URL`, `MAS_SECRET`, `COOP_MCP_URL`, `MCP_SERVER_SECRET`, `COOP_PEERS_JSON`, `COOP_FLEETS_JSON`. Register via `POST /agents/connect` instead.

`COOP_GRAPH=0` disables the overlay runner. Override bindings then fall back to a native skill when one exists; fill-only overlay skills fail as unsupported. Live G1 check: [LANGGRAPH_TEST.md](./LANGGRAPH_TEST.md).

### Connect-first recipes

Requires `agent:register` + High assurance (`gateway-service-key` or Admin; **not** `operator-demo-key`). Kinds: `agents_http` · `mas` · `mcp` · `a2a_peer` / `peer`.

```bash
# Lindle agents-http
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" -H "Content-Type: application/json" \
  -d '{"kind":"agents_http","base_url":"https://agents.example","auth_secret":"…","fleet_id":"procurement"}'

# MAS
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" -H "Content-Type: application/json" \
  -d '{"kind":"mas","base_url":"https://mas.example","auth_secret":"…","fleet_id":"procurement"}'

# Lindle MCP (tenant graph source)
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" -H "Content-Type: application/json" \
  -d '{"kind":"mcp","id":"mcp-lindle","base_url":"'"$LINDLE_API"'/mcp","auth_secret":"'"$MCP_SERVER_SECRET"'","fleet_id":"procurement"}'

# Pipeworx OCDS MCP (anonymous or Bearer)
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" -H "Content-Type: application/json" \
  -d '{"kind":"mcp","id":"pipeworx","base_url":"https://gateway.pipeworx.io/open-contracting/mcp/","auth_secret":"'"${PIPEWORX_API_KEY:-anonymous}"'","auth_style":"bearer","fleet_id":"procurement"}'

# Exa MCP (keyless, or EXA_API_KEY as Bearer). Skills are pinned; tools/list must advertise them.
curl -sS -X POST "$COOP_URL/agents/connect" \
  -H "Authorization: Bearer gateway-service-key" -H "Content-Type: application/json" \
  -d '{"kind":"mcp","id":"exa","base_url":"'"${EXA_MCP_URL:-https://mcp.exa.ai/mcp}"'","auth_secret":"'"${EXA_API_KEY:-}"'","auth_style":"bearer","fleet_id":"procurement","skills":["web_search_exa","web_fetch_exa"]}'
```

Read a stored result or run (Redis required):

```bash
curl -sS "$COOP_URL/results/$TASK_ID" -H "Authorization: Bearer $COOP_API_KEY"
curl -sS "$COOP_URL/runs/$WORKFLOW_ID" -H "Authorization: Bearer $COOP_API_KEY"
```

### Identity admin examples (Redis required, Admin + High assurance)

```bash
# Create principal
curl -sS -X POST "$COOP_URL/identity/principals" \
  -H "Authorization: Bearer admin-demo-key" -H "Content-Type: application/json" \
  -d '{"agent_id":"ops-1","tenant_id":"shared","roles":["operator"]}'

# Mint API key (plaintext returned once) & revoke by returned hash
curl -sS -X POST "$COOP_URL/identity/principals/ops-1/credentials/api" \
  -H "Authorization: Bearer admin-demo-key" -H "Content-Type: application/json" -d '{"label":"laptop"}'
curl -sS -X POST "$COOP_URL/identity/credentials/api/$HASH/revoke" \
  -H "Authorization: Bearer admin-demo-key"
```

### Health probes

| Path | Checks |
|------|--------|
| `GET /health` | Liveness (`{ "ok": true, "role": "auth_hub" }`) |
| `GET /ready` | Readiness: Redis PING, Temporal connect, registered agents `ensure_ready`, MCP connectors (`dependencies.connectors`), BC summary — returns **503** if required check fails |

---

## 2. Deployment Topology

Use Coop's own GCP project, SA, and secrets (do **not** copy Lindle Action secrets).

| Component | Local (`./scripts/up.sh`) | Production (GCP) |
|-----------|---------------------------|------------------|
| `coop-gateway` | compose `127.0.0.1:7090` | Cloud Run `coop-a2a` |
| Temporal server/UI | compose `:7233` / `:8088` | **Temporal Cloud** |
| `temporal-worker` | compose | Cloud Run `coop-temporal-worker` |
| Redis | compose Redis | Existing **Redis Cloud** (coordinate with Nick) |
| Lindle Agents | local `:8080` | Registered post-deploy via `POST /agents/connect` |

---

## 3. GCP Terraform (`Terraform/`)

```bash
cd Terraform
cp terraform.tfvars.example terraform.tfvars   # gitignored — edit
terraform init && terraform plan && terraform apply
```

Files: `apis.tf` (Run, Artifact Registry, Secret Manager, IAM) · `artifact_registry.tf` (repo `coop-a2a`) · `cloud_run.tf` (gateway + optional worker) · `iam.tf` / `iam_saaccount.tf` (deployer SA, no TF keys) · `secrets.tf` (Secret Manager shells + accessor).

Create deployer SA JSON key out-of-band → GitHub secret `GCP_SA_KEY`. Populate secret **versions** with `gcloud` (never commit values):

| Secret Manager id | Env var | Service |
|-------------------|---------|---------|
| `coop-redis-url` | `COOP_REDIS_URL` | gateway (+ `COOP_REQUIRE_REDIS=1`) |
| `coop-secrets-kek` | `COOP_SECRETS_KEK` | gateway |
| `agents-internal-secret` | `AGENTS_INTERNAL_SECRET` | gateway |
| `coop-api-key` | `COOP_API_KEY` | temporal-worker |
| `temporal-api-key` | `TEMPORAL_API_KEY` | gateway + temporal-worker |
| `mas-secret` / `mcp-server-secret` | optional | gateway (if ids set in tfvars) |

```bash
printf '%s' '…' | gcloud secrets versions add <secret-id> --data-file=-
```

---

## 4. Temporal Cloud Setup (once)

Prefer region `gcp-europe-west3` next to Coop `europe-central2`. Do **not** put Cloud vars in local `.env`.

```bash
brew install temporalio/brew/temporal-cloud
temporal cloud login && temporal cloud whoami
NAME=coop-procurement
temporal cloud namespace create --name "$NAME" --region gcp-europe-west3 \
  --api-key-auth-enabled --retention-days 30 --auto-confirm
HANDLE=$(temporal cloud namespace list --name "$NAME" -o json | jq -r '.Namespaces[0].namespace')
```

Mint a long-lived worker API key → Secret Manager `temporal-api-key` (+ GitHub secret `TEMPORAL_API_KEY`). Set `deploy_temporal_worker = true` in `terraform.tfvars` and redeploy.

---

## 5. GitHub Actions & Settings

**Workflows:** `ci.yml` (PR/push `main`: fmt, clippy, test) · `deploy.yml` (builds & deploys `coop-a2a` + `coop-temporal-worker` when `TEMPORAL_ADDRESS` is set) · `dependabot.yml` (weekly cargo/actions/docker/terraform).

**Variables:** `GCP_PROJECT_ID` · `GAR_LOCATION` (`europe-central2`) · `GCP_REGION` (`europe-central2`) · `TEMPORAL_ADDRESS` (`$HANDLE.tmprl.cloud:7233`) · `TEMPORAL_NAMESPACE` (`$HANDLE`) · `TEMPORAL_TASK_QUEUE` (`procurement`) · `COOP_DRY_RUN` (`0`).

**Secrets:** `GCP_SA_KEY` (deployer SA JSON; falls back to `GCP_TF_SA_KEY`) · `GCP_TF_SA_KEY` (Terraform SA JSON) · `COOP_API_KEY` · `TEMPORAL_API_KEY` · optional `MAS_SECRET` / `MCP_SERVER_SECRET` / `SLACK_DEPLOY_WEBHOOK_URL` (shared Lindle Scout deploy webhook).
