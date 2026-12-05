use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::guards::ApiTokens;
use crate::http::handlers::api::{failures, resends, sources, webhook_resends, webhooks};

pub fn routes(route: &mut Router) {
    // After the guard, so each person has their own count rather than sharing their address's.
    let throttle = Throttle::per_minute(120).bucket("api");

    route
        .middleware(Authenticate::via::<ApiTokens>())
        .middleware(throttle)
        .group(|route| {
            route.prefix("/v1").group(|route| {
                route.get("/sources", sources::index);
                route.get("/sources/{source}/stream", sources::stream::show);
                route.get("/webhooks", webhooks::index);
                route.get("/webhooks/{webhook}", webhooks::show);
                route.post("/webhooks/{webhook}/resends", webhook_resends::store);
                route
                    .post("/resends", resends::store)
                    .middleware(Throttle::per_minute(10).bucket("api-resends"));
                route.get("/failures", failures::index);
            });

            // The paths `unmissed` CLI 0.1.0 calls, kept so it goes on working.
            route.get("/sources", sources::index);
            route.get("/sources/{source}/stream", sources::stream::show);
        });

    route.fallback(async || laravel::abort(404));
}
