use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::guards::AgentTokens;
use crate::http::handlers::api::{
    cli_sources, destinations, failures, me, resends, sources, webhook_resends, webhooks,
};
use crate::http::middleware::{bearer_challenge, path_ids, prefixed_ids};

/// Each person's limit across `/api` and `/mcp`. After the guard, so each person has their own
/// count rather than sharing their address's.
pub fn throttle() -> Throttle {
    Throttle::per_minute(120).bucket("api")
}

pub fn routes(route: &mut Router) {
    route
        .middleware(prefixed_ids)
        .middleware(bearer_challenge)
        .middleware(Authenticate::via::<AgentTokens>())
        .middleware(throttle())
        .middleware(path_ids)
        .group(|route| {
            route.prefix("/v1").group(|route| {
                route.get("/me", me::show);
                route.get("/sources", sources::index);
                route.post("/sources", sources::store);
                route.get("/sources/{source}", sources::show);
                route.patch("/sources/{source}", sources::update);
                route.delete("/sources/{source}", sources::destroy);
                route.get("/sources/{source}/stream", sources::stream::show);
                route.post("/sources/{source}/destinations", sources::destinations::store);
                route.patch(
                    "/sources/{source}/destinations/{destination}",
                    sources::destinations::update,
                );
                route.delete(
                    "/sources/{source}/destinations/{destination}",
                    sources::destinations::destroy,
                );
                route.get("/destinations", destinations::index);
                route.post("/destinations", destinations::store);
                route.get("/destinations/{destination}", destinations::show);
                route.patch("/destinations/{destination}", destinations::update);
                route.delete("/destinations/{destination}", destinations::destroy);
                route.get("/webhooks", webhooks::index);
                route.get("/webhooks/{webhook}", webhooks::show);
                route.post("/webhooks/{webhook}/resends", webhook_resends::store);
                route.post("/resends", resends::store);
                route.get("/failures", failures::index);
            });

            // The paths `unmissed` CLI 0.1.0 calls, kept so it goes on working.
            route.get("/sources", cli_sources::index);
            route.get("/sources/{source}/stream", sources::stream::show);
        });

    route.fallback(async || laravel::abort(404));
}
