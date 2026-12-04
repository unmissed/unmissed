use laravel::foundation::ApplicationBuilder;
use laravel::http::client::Client;
use laravel::http::middleware::SpoofMethods;
use laravel::inertia::props;
use laravel::prelude::*;
use laravel::rate_limit::TooManyAttempts;
use laravel::{Application, inertia, model};
use serde_json::json;

use crate::actions::metrics::{self, PendingCounts};
use crate::http::handlers::{invites, joins};
use crate::http::middleware::{HandleInertiaRequests, same_origin_referrer};
use crate::models::User;
use crate::routes;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_schema(laravel::db::schema!("database/schema"))
        .with_logging(|logging, config| {
            crate::redacted_stderr::warn_unredacted(&config.logging);
            if let Some(provider) = crate::telemetry::provider(config) {
                logging.tracer_provider(provider);
            }
        })
        .with_services(|services| {
            services.instance(PendingCounts::default());
            // Apps and alert URLs see Unmissed calling, unless a sender's own User-Agent is forwarded...
            services.instance(Client::new().user_agent(concat!("Unmissed/", env!("CARGO_PKG_VERSION"))));
        })
        .with_ticks(|ticks, _| {
            ticks
                .every(1.seconds(), metrics::flush)
                .name("unmissed:flush-metrics")
                .run_on_shutdown();
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .routes(routes::ingest::routes)
                .routes(routes::metrics::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_errors(|errors, _| {
            errors.dont_flash(["signing_secret"]);
            errors.render(|error: &TooManyAttempts, request, status| {
                if request.expects_json() {
                    return None;
                }
                let message = too_many_attempts(request, error.retry_after().as_millis().div_ceil(1_000).max(1));

                Some(
                    request
                        .inertia()?
                        .render(
                            "Error",
                            props! { error => json!({ "status": status.as_u16(), "message": message }) },
                        )
                        .with_status(status),
                )
            });
        })
        .with_middleware(|middleware, _| {
            // Behind a proxy every visitor shares its address, so rate limits would too. Trusting it
            // is opt-in: a trusted proxy's `X-Forwarded-For` decides who the visitor is.
            let proxies = std::env::var("TRUSTED_PROXIES").unwrap_or_default();
            if !proxies.trim().is_empty()
                && let Err(error) = middleware.try_trust_proxies(proxies.split(',').map(str::trim))
            {
                eprintln!("TRUSTED_PROXIES is ignored: {error}");
            }
            // A webhook's method is whatever the sender used. A `_method` field or override header
            // must never turn a signed POST into a PATCH, and the app's own forms send real methods.
            middleware.remove::<SpoofMethods>();
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
                web.append(same_origin_referrer);
            });
        })
}

/// What a throttled page says, with the same wait as its `Retry-After` header.
fn too_many_attempts(request: &Request, seconds: u128) -> String {
    let minutes = seconds.div_ceil(60);
    let wait = match seconds {
        1 => "1 second".to_owned(),
        2..60 => format!("{seconds} seconds"),
        _ if minutes == 1 => "1 minute".to_owned(),
        _ => format!("{minutes} minutes"),
    };

    if request.route_is(invites::store) {
        format!("That's a lot of invites. Try again in {wait}.")
    } else if request.route_is(joins::create) || request.route_is(joins::store) {
        format!("Too many tries. Wait {wait} and open your invite link again.")
    } else {
        format!("Too many tries. Try again in {wait}.")
    }
}

pub fn create() -> Application {
    configure().create()
}
