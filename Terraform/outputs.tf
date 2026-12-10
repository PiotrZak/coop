output "artifact_registry" {
  value = google_artifact_registry_repository.coop.name
}

output "cloud_run_uri" {
  value = google_cloud_run_v2_service.coop.uri
}

output "image_prefix" {
  value = "${var.gar_location}-docker.pkg.dev/${var.project_id}/${var.service_name}"
}

output "temporal_worker_uri" {
  value = try(google_cloud_run_v2_service.temporal_worker[0].uri, null)
}

output "temporal_worker_image" {
  value = "${var.gar_location}-docker.pkg.dev/${var.project_id}/${var.service_name}/temporal-worker"
}

output "github_sa_email" {
  value = local.github_sa_email
}

output "run_runtime_sa_email" {
  value = try(google_service_account.run_runtime[0].email, null)
}
