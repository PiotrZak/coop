locals {
  run_sa_email = var.create_run_runtime_sa ? google_service_account.run_runtime[0].email : null
}

resource "google_cloud_run_v2_service" "coop" {
  name     = var.service_name
  location = var.region
  project  = var.project_id

  template {
    service_account = local.run_sa_email

    containers {
      # First apply may use placeholder; CI overwrites with real image.
      image = "${var.gar_location}-docker.pkg.dev/${var.project_id}/${var.service_name}/${var.image_tag}"

      ports {
        container_port = 8080
      }

      env {
        name  = "RUST_LOG"
        value = "info"
      }
      env {
        name  = "COOP_PROCUREMENT_ORCHESTRATOR"
        value = var.procurement_orchestrator
      }

      dynamic "env" {
        for_each = var.temporal_address != "" ? [1] : []
        content {
          name  = "TEMPORAL_ADDRESS"
          value = var.temporal_address
        }
      }

      dynamic "env" {
        for_each = var.temporal_address != "" ? [1] : []
        content {
          name  = "TEMPORAL_NAMESPACE"
          value = var.temporal_namespace
        }
      }

      dynamic "env" {
        for_each = var.temporal_address != "" ? [1] : []
        content {
          name  = "TEMPORAL_TASK_QUEUE"
          value = var.temporal_task_queue
        }
      }

      dynamic "env" {
        for_each = var.temporal_address != "" && var.temporal_api_key_secret != "" ? [1] : []
        content {
          name = "TEMPORAL_API_KEY"
          value_source {
            secret_key_ref {
              secret  = var.temporal_api_key_secret
              version = "latest"
            }
          }
        }
      }

      dynamic "env" {
        for_each = var.agents_service_url != "" ? [1] : []
        content {
          name  = "AGENTS_SERVICE_URL"
          value = var.agents_service_url
        }
      }

      dynamic "env" {
        for_each = var.agents_internal_secret_id != "" ? [1] : []
        content {
          name = "AGENTS_INTERNAL_SECRET"
          value_source {
            secret_key_ref {
              secret  = var.agents_internal_secret_id
              version = "latest"
            }
          }
        }
      }

      dynamic "env" {
        for_each = var.mas_base_url != "" ? [1] : []
        content {
          name  = "MAS_BASE_URL"
          value = var.mas_base_url
        }
      }

      dynamic "env" {
        for_each = var.mas_secret_id != "" ? [1] : []
        content {
          name = "MAS_SECRET"
          value_source {
            secret_key_ref {
              secret  = var.mas_secret_id
              version = "latest"
            }
          }
        }
      }

      dynamic "env" {
        for_each = var.mcp_url != "" ? [1] : []
        content {
          name  = "COOP_MCP_URL"
          value = var.mcp_url
        }
      }

      dynamic "env" {
        for_each = var.mcp_server_secret_id != "" ? [1] : []
        content {
          name = "MCP_SERVER_SECRET"
          value_source {
            secret_key_ref {
              secret  = var.mcp_server_secret_id
              version = "latest"
            }
          }
        }
      }

      dynamic "env" {
        for_each = var.coop_redis_url_secret != "" ? [1] : []
        content {
          name  = "COOP_REQUIRE_REDIS"
          value = "1"
        }
      }

      dynamic "env" {
        for_each = var.coop_redis_url_secret != "" ? [1] : []
        content {
          name = "COOP_REDIS_URL"
          value_source {
            secret_key_ref {
              secret  = var.coop_redis_url_secret
              version = "latest"
            }
          }
        }
      }

      dynamic "env" {
        for_each = var.coop_secrets_kek_secret != "" ? [1] : []
        content {
          name = "COOP_SECRETS_KEK"
          value_source {
            secret_key_ref {
              secret  = var.coop_secrets_kek_secret
              version = "latest"
            }
          }
        }
      }

      resources {
        limits = {
          cpu    = var.service_cpu
          memory = var.service_memory
        }
      }
    }

    scaling {
      min_instance_count = var.gateway_min_instances
      max_instance_count = var.gateway_max_instances
    }
  }

  traffic {
    type    = "TRAFFIC_TARGET_ALLOCATION_TYPE_LATEST"
    percent = 100
  }

  depends_on = [
    google_artifact_registry_repository.coop,
    google_project_service.run,
  ]
  lifecycle {
    # deploy.yml owns the image and deployment labels.
    ignore_changes = [
      template[0].containers[0].image,
      template[0].labels,
      labels,
      client,
      client_version,
    ]
  }
}

resource "google_cloud_run_v2_service_iam_member" "public_invoker" {
  count = var.allow_unauthenticated ? 1 : 0

  project  = var.project_id
  location = var.region
  name     = google_cloud_run_v2_service.coop.name
  role     = "roles/run.invoker"
  member   = "allUsers"
}

# ContractPipeline Temporal worker — polls Temporal Cloud; calls Coop gateway.
resource "google_cloud_run_v2_service" "temporal_worker" {
  count = var.deploy_temporal_worker ? 1 : 0

  name     = var.temporal_worker_name
  location = var.region
  project  = var.project_id

  template {
    service_account = local.run_sa_email

    containers {
      image = "${var.gar_location}-docker.pkg.dev/${var.project_id}/${var.service_name}/temporal-worker:${var.temporal_worker_image_tag}"

      env {
        name  = "RUST_LOG"
        value = "info"
      }
      env {
        name  = "TEMPORAL_ADDRESS"
        value = var.temporal_address
      }
      env {
        name  = "TEMPORAL_NAMESPACE"
        value = var.temporal_namespace
      }
      env {
        name  = "TEMPORAL_TASK_QUEUE"
        value = var.temporal_task_queue
      }
      env {
        name  = "COOP_BASE_URL"
        value = var.coop_base_url != "" ? var.coop_base_url : google_cloud_run_v2_service.coop.uri
      }
      env {
        name  = "COOP_DRY_RUN"
        value = var.coop_dry_run
      }

      dynamic "env" {
        for_each = var.coop_api_key_secret != "" ? [1] : []
        content {
          name = "COOP_API_KEY"
          value_source {
            secret_key_ref {
              secret  = var.coop_api_key_secret
              version = "latest"
            }
          }
        }
      }

      dynamic "env" {
        for_each = var.temporal_api_key_secret != "" ? [1] : []
        content {
          name = "TEMPORAL_API_KEY"
          value_source {
            secret_key_ref {
              secret  = var.temporal_api_key_secret
              version = "latest"
            }
          }
        }
      }

      resources {
        limits = {
          cpu    = var.service_cpu
          memory = var.service_memory
        }
        cpu_idle          = true
        startup_cpu_boost = true
      }
    }
    
    scaling {
      min_instance_count = var.worker_min_instances
      max_instance_count = var.worker_max_instances
    }
  }

  traffic {
    type    = "TRAFFIC_TARGET_ALLOCATION_TYPE_LATEST"
    percent = 100
  }

  depends_on = [
    google_artifact_registry_repository.coop,
    google_project_service.run,
  ]
  lifecycle {
    # deploy.yml owns the image and deployment labels.
    ignore_changes = [
      template[0].containers[0].image,
      template[0].labels,
      labels,
      client,
      client_version,
    ]
  }
}
