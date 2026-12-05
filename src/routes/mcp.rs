use laravel::auth::Authenticate;
use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::ApiTokens;
use crate::http::handlers::{mcp, mcp_raw};
use crate::http::middleware::{keep_raw_body, mcp_challenge};

/// Spike: outside the `web` and `api` groups, so no session, CSRF check, or `/api` prefix.
pub fn routes(route: &mut Router) {
    route
        .middleware(mcp_challenge)
        .middleware(Authenticate::via::<ApiTokens>())
        // Laravel would parse the JSON-RPC body itself, trimming strings and nulling empty ones...
        .middleware(keep_raw_body)
        .middleware(LimitBody::megabytes(1))
        .middleware(Throttle::per_minute(120))
        .group(|route| {
            route.post("/mcp", mcp::store);
            route.post("/mcp-raw", mcp_raw::store);
        });

    route.get("/.well-known/oauth-protected-resource/mcp", protected_resource);
}

/// RFC 9728 metadata. The OAuth thread adds `authorization_servers` and `scopes_supported`.
async fn protected_resource() -> Json<serde_json::Value> {
    Json(json!({
        "resource": laravel::url::to("/mcp"),
        "authorization_servers": [],
        "bearer_methods_supported": ["header"],
        "resource_name": "Unmissed",
    }))
}
