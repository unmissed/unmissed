use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{PreventRequestForgery, Throttle};
use laravel::prelude::*;
use laravel::rate_limit::Limit;
use laravel::routing::{Action, resource};

use crate::http::handlers::{
    alert_tests, alerts, audit_log, connected_apps, destinations, invites, joins, oauth, overview, password,
    password_resets, sessions, setup, sources, team, tokens, users, webhook_resends, webhooks,
};

pub fn routes(route: &mut Router) {
    // Opening an invite link says whether its token works, so looking counts the same as joining.
    let join = Throttle::per_minute(10).bucket("join");
    // The same goes for reset links, and asking for one sends an email.
    let reset = Throttle::per_minute(10).bucket("password-resets");

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/setup", setup::create);
        // Each try guesses the setup code.
        route
            .post("/setup", setup::store)
            .middleware(Throttle::per_minute(10).bucket("setup"));
        route.get("/login", sessions::create);
        // Each try guesses a password, whichever email it names.
        route
            .post("/login", sessions::store)
            .middleware(Throttle::per_minute(10).bucket("login"));
        route.get("/join", joins::create).middleware(join.clone());
        route.post("/join", joins::store).middleware(join);
        route.get("/forgot-password", password_resets::create);
        route
            .post("/forgot-password", password_resets::store)
            .middleware(reset.clone());
        route
            .post("/reset-password", password_resets::update)
            .middleware(reset.clone());
    });

    // Opened while signed in, a reset link points to the Password page instead.
    route.get("/reset-password", password_resets::edit).middleware(reset);

    route.middleware(Authenticate).group(|route| {
        route.get("/", overview::index);
        resource!(sources);
        resource!(sources::destinations::{index, store, update, destroy});
        resource!(sources::connections::{store});
        resource!(destinations::{index, show, destroy});
        resource!(destinations::signing::{update}).single();
        resource!(destinations::secret::{store}).single();
        resource!(sources::replays::{store});
        resource!(sources::backlog::{store});
        resource!(sources::test_webhooks::{store}).middleware(Throttle::per_minute(10).bucket("test-webhooks"));
        resource!(alerts::{index, store, update, destroy});
        resource!(alerts::pause::{store, destroy}).single();
        // Each test calls out to whatever URL was typed.
        resource!(alert_tests::{store}).middleware(Throttle::per_minute(10).bucket("alert-tests"));
        route.get("/team", team::index);
        route.get("/audit-log", audit_log::index);
        resource!(invites::{store, destroy}).middleware_for(
            [Action::Store],
            // The day first, so a 429 waits for the limit that's actually blocking.
            Throttle::per_day(100).and(Limit::per_minute(10)).bucket("invites"),
        );
        resource!(users::{update, destroy});
        resource!(users::password_resets::{store}).middleware(Throttle::per_minute(10).bucket("password-links"));
        // Each try checks the current password, so guessing it is limited like logging in.
        resource!(password::{edit, update})
            .single()
            .middleware_for([Action::Update], Throttle::per_minute(5).bucket("password"));
        route.get("/tokens", tokens::index);
        route.post("/tokens", tokens::store);
        route.delete("/tokens/{api_token}", tokens::destroy);
        route.delete("/connected-apps/{oauth_grant}", connected_apps::destroy);
        // Opening the consent screen fetches the app's details, so looking counts the same as answering.
        let consent = Throttle::per_minute(30).bucket("oauth-authorize");
        route
            .get("/oauth/authorize", oauth::authorizations::create)
            .middleware(consent.clone());
        route
            .post("/oauth/authorize", oauth::authorizations::store)
            .middleware(consent);
        route.get("/webhooks/{webhook}", webhooks::show);
        route.post("/webhooks/{webhook}/resends", webhook_resends::store);
        route.delete("/logout", sessions::destroy);
    });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
