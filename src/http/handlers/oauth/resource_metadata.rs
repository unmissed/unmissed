use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::oauth::{Resource, SCOPES, issuer};

/// Protected resource metadata (RFC 9728) for `/mcp` and `/api/v1`, at
/// `/.well-known/oauth-protected-resource` followed by the resource's path.
pub async fn show(request: Request) -> Json<Value> {
    let path = request
        .path()
        .trim_start_matches("/.well-known/oauth-protected-resource");
    let resource = Resource::for_path(path);
    let name = match resource {
        Resource::Mcp => "Unmissed MCP server",
        Resource::Api => "Unmissed API",
    };

    Json(json!({
        "resource": resource.uri(),
        "authorization_servers": [issuer()],
        "scopes_supported": SCOPES,
        "bearer_methods_supported": ["header"],
        "resource_name": name,
    }))
}
