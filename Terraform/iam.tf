# Prefer iam_member over iam_binding so we do not clobber other role members.
# Mirrors Lindle Terraform/API/iam_permissions.tf (run.developer, not run.admin).

locals {
  github_sa_email  = var.create_github_sa ? google_service_account.github_sa[0].email : var.github_sa_email
  github_sa_member = "serviceAccount:${local.github_sa_email}"
}

check "github_sa_configured" {
  assert {
    condition = var.create_github_sa || (
      can(regex("^[a-z0-9-]+@[a-z0-9-]+\\.iam\\.gserviceaccount\\.com$", var.github_sa_email))
      && !strcontains(var.github_sa_email, "your-gcp-project-id")
    )
    error_message = "Set create_github_sa = true, or github_sa_email to a real …@PROJECT.iam.gserviceaccount.com (not a placeholder)."
  }
}

resource "google_project_iam_member" "cloudrun_deployer" {
  project = var.project_id
  role    = "roles/run.developer"
  member  = local.github_sa_member
}

resource "google_project_iam_member" "cloudrun_sa_user" {
  project = var.project_id
  role    = "roles/iam.serviceAccountUser"
  member  = local.github_sa_member
}

resource "google_project_iam_member" "artifact_registry_writer" {
  project = var.project_id
  role    = "roles/artifactregistry.writer"
  member  = local.github_sa_member
}

resource "google_project_iam_member" "secretmanager_accessor" {
  project = var.project_id
  role    = "roles/secretmanager.secretAccessor"
  member  = local.github_sa_member
}
