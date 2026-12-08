use laravel::config::Section;
use laravel::prelude::*;
use sha2::{Digest, Sha256};

use crate::actions;
use crate::config::metrics::Metrics;

/// Prometheus metrics, for scrapers holding `METRICS_TOKEN`. Without the variable, there's no
/// endpoint at all...
pub async fn show(metrics: Section<Metrics>, request: Request) -> laravel::Result<Response> {
    let Some(expected) = metrics.token.as_deref().filter(|token| !token.is_empty()) else {
        laravel::abort!(404);
    };

    // Hashing first makes both sides the same length, and the comparison looks at every byte
    // whatever it finds, so timing says nothing about how much of the token was right.
    let given = Sha256::digest(request.bearer_token().unwrap_or_default().as_bytes());
    let expected = Sha256::digest(expected.as_bytes());
    let differences = given.iter().zip(expected.iter()).fold(0, |acc, (a, b)| acc | (a ^ b));
    if differences != 0 {
        laravel::abort!(401);
    }

    let body = actions::metrics::render().await?;

    Ok(body
        .into_response()
        .with_header("content-type", "text/plain; version=0.0.4; charset=utf-8"))
}
