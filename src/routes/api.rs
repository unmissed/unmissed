use laravel::auth::Authenticate;
use laravel::config::Section;
use laravel::http::middleware::Throttle;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::config::rate_limits::RateLimits;
use crate::http::guards::AgentTokens;
use crate::http::handlers::api::{destinations, failures, me, resends, sources, webhook_resends, webhooks};
use crate::http::middleware::{bearer_challenge, path_ids, prefixed_ids};

/// Each person's limit across `/api` and `/mcp`. After the guard, so each person has their own
/// count rather than sharing their address's.
#[middleware]
pub async fn throttle(limits: Section<RateLimits>, request: Request, next: Next) -> laravel::Result<Response> {
    Throttle::new(limits.api.limit())
        .bucket("api")
        .handle(request, next)
        .await
}

pub fn routes(route: &mut Router) {
    route
        .middleware(prefixed_ids)
        .middleware(bearer_challenge)
        .middleware(Authenticate::via::<AgentTokens>())
        .middleware(throttle)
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
        });

    route.fallback(async || laravel::abort(404));
}
