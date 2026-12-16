# Adopt the Artifact Registry repo created earlier by deploy.yml.
import {
  to = google_artifact_registry_repository.coop
  id = "projects/${var.project_id}/locations/${var.gar_location}/repositories/${var.service_name}"
}
# Adopt agents-internal-secret, created by hand before Terraform.
import {
  to = google_secret_manager_secret.app["agents-internal-secret"]
  id = "projects/${var.project_id}/secrets/${var.agents_internal_secret_id}"
}
