//! Worker configuration — env only (no Temporal / Coop I/O).

#[derive(Debug, Clone)]
pub struct CoopConfig {
    pub base_url: String,
    pub api_key: String,
    /// Passed through to `procurement.sequence` (does not skip Coop).
    pub dry_run: bool,
}

impl CoopConfig {
    pub fn from_env() -> Self {
        let dry_run = matches!(
            std::env::var("COOP_DRY_RUN")
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "1" | "true" | "yes"
        );
        Self {
            base_url: std::env::var("COOP_BASE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:7090".into())
                .trim_end_matches('/')
                .to_string(),
            api_key: std::env::var("COOP_API_KEY")
                .unwrap_or_else(|_| "gateway-service-key".into()),
            dry_run,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TemporalConfig {
    pub address: String,
    pub namespace: String,
    pub task_queue: String,
}

impl TemporalConfig {
    pub fn from_env(default_task_queue: &str) -> Self {
        Self {
            address: std::env::var("TEMPORAL_ADDRESS").unwrap_or_else(|_| "localhost:7233".into()),
            namespace: std::env::var("TEMPORAL_NAMESPACE").unwrap_or_else(|_| "default".into()),
            task_queue: std::env::var("TEMPORAL_TASK_QUEUE")
                .unwrap_or_else(|_| default_task_queue.into()),
        }
    }

    pub fn http_url(&self) -> String {
        if self.address.starts_with("http://") || self.address.starts_with("https://") {
            self.address.clone()
        } else {
            format!("http://{}", self.address)
        }
    }
}
