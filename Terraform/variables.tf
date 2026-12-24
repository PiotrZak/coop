variable "project_id" {
  description = "Google Cloud Project ID (your project — not Lindle's)"
  type        = string
}

variable "region" {
  description = "Google Cloud region"
  type        = string
  default     = "europe-central2"
}

variable "service_name" {
  description = "Cloud Run + Artifact Registry repository id for the gateway"
  type        = string
  default     = "coop-a2a"
}

variable "image_tag" {
  description = "Gateway image tag (e.g. prod-<git-sha>). Placeholder until first CI push."
  type        = string
  default     = "placeholder"
}

variable "github_sa_email" {
  description = "Deployer SA email when create_github_sa=false (must already exist)"
  type        = string
  default     = ""
}

variable "create_github_sa" {
  description = "Create github-actions-deployer SA (keys still out-of-band)"
  type        = bool
  default     = false
}

variable "create_run_runtime_sa" {
  description = "Create dedicated Cloud Run runtime SA with Secret Manager access"
  type        = bool
  default     = true
}

variable "gar_location" {
  description = "Artifact Registry location"
  type        = string
  default     = "europe-central2"
}

variable "allow_unauthenticated" {
  description = "Whether gateway Cloud Run allows unauthenticated invocations (Agent Card / A2A)"
  type        = bool
  default     = true
}

# --- Gateway upstreams (non-secret) ---

variable "agents_service_url" {
  description = "Lindle Backend.Agents (or stub) base URL for AGENTS_SERVICE_URL"
  type        = string
  default     = ""
}

variable "mas_base_url" {
  description = "Optional MAS_BASE_URL"
  type        = string
  default     = ""
}

variable "mcp_url" {
  description = "Optional COOP_MCP_URL"
  type        = string
  default     = ""
}

variable "procurement_orchestrator" {
  description = "COOP_PROCUREMENT_ORCHESTRATOR (1/0). Default 0 — Temporal owns multi-hop in prod; set 1 only for demo sequencer."
  type        = string
  default     = "0"
}

# --- Secret Manager secret ids (values set out-of-band via gcloud) ---

variable "agents_internal_secret_id" {
  description = "Secret id for AGENTS_INTERNAL_SECRET (empty = skip)"
  type        = string
  default     = "agents-internal-secret"
}

variable "coop_redis_url_secret" {
  description = "Secret id for COOP_REDIS_URL (Nick Redis Cloud rediss://). Empty = skip Iris."
  type        = string
  default     = "coop-redis-url"
}

variable "coop_secrets_kek_secret" {
  description = "Secret id for COOP_SECRETS_KEK (Iris outbound agent encryption). Empty = skip."
  type        = string
  default     = "coop-secrets-kek"
}

variable "coop_api_key_secret" {
  description = "Secret id for worker COOP_API_KEY"
  type        = string
  default     = "coop-api-key"
}

variable "temporal_api_key_secret" {
  description = "Secret id for TEMPORAL_API_KEY (Temporal Cloud worker auth). Empty = skip."
  type        = string
  default     = "temporal-api-key"
}

variable "mas_secret_id" {
  description = "Secret id for MAS_SECRET (empty = skip)"
  type        = string
  default     = ""
}

variable "mcp_server_secret_id" {
  description = "Secret id for MCP_SERVER_SECRET (empty = skip)"
  type        = string
  default     = ""
}

# --- Temporal worker ---

variable "temporal_worker_name" {
  description = "Cloud Run service name for the ContractPipeline Temporal worker"
  type        = string
  default     = "coop-temporal-worker"
}

variable "temporal_worker_image_tag" {
  description = "Image tag for coop-temporal worker"
  type        = string
  default     = "placeholder"
}

variable "temporal_address" {
  description = "Temporal Cloud frontend host:port (no scheme)"
  type        = string
  default     = ""
}

variable "temporal_namespace" {
  description = "Temporal namespace"
  type        = string
  default     = "default"
}

variable "temporal_task_queue" {
  description = "Task queue polled by the worker"
  type        = string
  default     = "procurement"
}

variable "coop_base_url" {
  description = "Gateway base URL for the worker (empty → gateway Cloud Run URI)"
  type        = string
  default     = ""
}

variable "coop_dry_run" {
  description = "Worker COOP_DRY_RUN (1 = plan hops only)"
  type        = string
  default     = "0"
}

variable "deploy_temporal_worker" {
  description = "Create Cloud Run service for coop-temporal worker"
  type        = bool
  default     = false
}
variable "worker_min_instances" {
  description = "Temporal worker min instances. 1 = running (polls Temporal Cloud), 0 = parked (stopped, no cost)"
  type        = number
  default     = 1
}

variable "worker_max_instances" {
  description = "Temporal worker max instances (cost cap under load)"
  type        = number
  default     = 3
}

variable "gateway_min_instances" {
  description = "Gateway min instances. 0 = scale to zero when idle (cold start on first request)"
  type        = number
  default     = 0
}

variable "gateway_max_instances" {
  description = "Gateway max instances (cost cap under load)"
  type        = number
  default     = 3
}

variable "service_cpu" {
  description = "CPU limit per instance for the gateway and worker Cloud Run services"
  type        = string
  default     = "1"
}

variable "service_memory" {
  description = "Memory limit per instance for the gateway and worker Cloud Run services"
  type        = string
  default     = "512Mi"
}
