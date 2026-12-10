# Optional deployer SA (Lindle shape) — keys are NEVER created in Terraform.
# Create / rotate a JSON key out-of-band and store only as GitHub secret GCP_SA_KEY.

resource "google_service_account" "github_sa" {
  count = var.create_github_sa ? 1 : 0

  project      = var.project_id
  account_id   = "github-actions-deployer"
  display_name = "GitHub Actions Deployer (Coop)"
}
