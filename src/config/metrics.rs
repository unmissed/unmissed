use laravel::config::Section;

/// Prometheus scraping, which stays off until a token is set.
#[derive(Debug, Clone, Section)]
pub struct Metrics {
    #[env("METRICS_TOKEN")]
    pub token: Option<String>,
}
