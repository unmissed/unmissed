use laravel::auth::Authenticate;
use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::http::guards::AgentTokens;
use crate::http::handlers::mcp;
use crate::http::middleware::{bearer_challenge, keep_raw_body};
use crate::routes::api;

/// The MCP server agents connect to. Outside the `web` and `api` groups, so there's no session,
/// CSRF check or `/api` prefix.
pub fn routes(route: &mut Router) {
    route
        .middleware(bearer_challenge)
        .middleware(Authenticate::via::<AgentTokens>())
        .middleware(api::throttle())
        // Laravel would parse the JSON-RPC body itself, trimming strings and nulling empty ones...
        .middleware(keep_raw_body)
        .middleware(LimitBody::megabytes(1))
        .group(|route| {
            route.post("/mcp", mcp::store);
        });
}
