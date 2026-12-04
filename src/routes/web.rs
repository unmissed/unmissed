use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;
use laravel::routing::resource;

use crate::http::handlers::{alerts, sessions, setup, sources, webhook_resends, webhooks};

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/setup", setup::create);
        route.post("/setup", setup::store);
        route.get("/login", sessions::create);
        route.post("/login", sessions::store);
    });

    route.middleware(Authenticate).group(|route| {
        route.get("/", async || redirect!(sources::index));
        resource!(sources);
        resource!(sources::destinations::{store, update, destroy}).shallow();
        resource!(sources::replays::{store});
        resource!(alerts::{index, store, destroy});
        resource!(alerts::pings::{store}).shallow();
        route.get("/webhooks/{webhook}", webhooks::show);
        route.post("/webhooks/{webhook}/resends", webhook_resends::store);
        route.delete("/logout", sessions::destroy);
    });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
