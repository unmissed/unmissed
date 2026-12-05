use laravel::http::header::{self, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::oauth::{self, Resource};

/// Points an app without a working token at how to get one (RFC 9728): a `401` with a
/// `WWW-Authenticate` challenge naming the resource's metadata and the scope to ask for.
#[middleware]
pub async fn bearer_challenge(request: Request, next: Next) -> laravel::Result<Response> {
    let resource = Resource::for_path(request.path());
    let sent_token = request.bearer_token().is_some();
    let response = next.run(request).await;
    // `Authenticate` sends a guest that doesn't ask for JSON to the login page, since the app has one...
    if response.status() != StatusCode::UNAUTHORIZED && !response.status().is_redirection() {
        return Ok(response);
    }

    let mut response = (StatusCode::UNAUTHORIZED, Json(json!({ "message": "Unauthenticated." }))).into_response();
    if let Ok(value) = HeaderValue::from_str(&oauth::challenge(resource, sent_token)) {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, value);
    }

    Ok(response)
}
