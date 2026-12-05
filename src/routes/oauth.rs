use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::actions::oauth::Resource;
use crate::http::handlers::oauth::{resource_metadata, revocations, server_metadata, tokens};

/// What apps call before and after the consent screen, outside the `web` group, so there's no
/// session or CSRF check, and outside `api`, so there's no `/api` prefix.
pub fn routes(route: &mut Router) {
    route.get("/.well-known/oauth-authorization-server", server_metadata::show);
    for resource in Resource::ALL {
        route.get(
            &format!("/.well-known/oauth-protected-resource{}", resource.path()),
            resource_metadata::show,
        );
    }

    route
        .post("/oauth/token", tokens::store)
        .middleware(Throttle::per_minute(60).bucket("oauth-token"));
    route
        .post("/oauth/revoke", revocations::store)
        .middleware(Throttle::per_minute(60).bucket("oauth-revoke"));
}
