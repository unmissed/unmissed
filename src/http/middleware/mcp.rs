use laravel::http::header::{self, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

/// Spike: points a client that isn't signed in at the protected resource metadata (RFC 9728),
/// where the OAuth work will list its authorization server.
#[middleware]
pub async fn mcp_challenge(request: Request, next: Next) -> laravel::Result<Response> {
    let path = request.path().to_owned();
    let response = next.run(request).await;
    // `Authenticate` sends a guest that doesn't ask for JSON to the login page, since the app has one...
    if response.status() != StatusCode::UNAUTHORIZED && !response.status().is_redirection() {
        return Ok(response);
    }

    let metadata = laravel::url::to(&format!("/.well-known/oauth-protected-resource{path}"));
    let mut response = (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "message": "Unauthenticated." })),
    )
        .into_response();
    if let Ok(value) = HeaderValue::from_str(&format!(r#"Bearer resource_metadata="{metadata}""#)) {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, value);
    }

    Ok(response)
}
