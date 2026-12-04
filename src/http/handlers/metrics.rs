use laravel::prelude::*;
use sha2::{Digest, Sha256};

use crate::actions;

/// Prometheus metrics, for scrapers holding `METRICS_TOKEN`. Without the variable, there's no
/// endpoint at all...
pub async fn show(request: Request) -> laravel::Result<Response> {
    let Some(expected) = std::env::var("METRICS_TOKEN").ok().filter(|token| !token.is_empty()) else {
        laravel::abort!(404);
    };

    // Comparing hashes keeps the comparison from leaking how much of the token was right...
    let given = request.bearer_token().unwrap_or_default();
    if Sha256::digest(given.as_bytes()) != Sha256::digest(expected.as_bytes()) {
        laravel::abort!(401);
    }

    let body = actions::metrics::render().await?;

    Ok(body
        .into_response()
        .with_header("content-type", "text/plain; version=0.0.4; charset=utf-8"))
}
