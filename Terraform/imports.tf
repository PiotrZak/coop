# Adopt the Artifact Registry repo created earlier by deploy.yml.
import {
  to = google_artifact_registry_repository.coop
  id = "projects/${var.project_id}/locations/${var.gar_location}/repositories/${var.service_name}"
}
