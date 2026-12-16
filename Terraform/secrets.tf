# Secret Manager shells — set values out-of-band (`gcloud secrets versions add`).
# Cloud Run mounts them; do not put secret values in tfvars or git.

locals {
  secret_ids = toset(compact([
    var.agents_internal_secret_id,
    var.coop_api_key_secret,
    var.coop_redis_url_secret,
    var.coop_secrets_kek_secret,
    var.temporal_api_key_secret,
    var.mas_secret_id,
    var.mcp_server_secret_id,
  ]))
}

resource "google_secret_manager_secret" "app" {
  for_each = local.secret_ids

  project   = var.project_id
  secret_id = each.value

  replication {
    auto {}
  }
  lifecycle {
    # Never delete or replace secrets: their values live only in Secret Manager.
    prevent_destroy = true
  }

  depends_on = [google_project_service.secretmanager]
}

# Runtime SA for Cloud Run (default compute SA can also work; explicit is clearer).
resource "google_service_account" "run_runtime" {
  count = var.create_run_runtime_sa ? 1 : 0

  project      = var.project_id
  account_id   = "coop-run-runtime"
  display_name = "Coop Cloud Run runtime"
}

resource "google_secret_manager_secret_iam_member" "run_runtime_accessor" {
  for_each = var.create_run_runtime_sa ? local.secret_ids : toset([])

  project   = var.project_id
  secret_id = google_secret_manager_secret.app[each.value].secret_id
  role      = "roles/secretmanager.secretAccessor"
  member    = "serviceAccount:${google_service_account.run_runtime[0].email}"
}
