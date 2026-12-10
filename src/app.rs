use laravel::foundation::ApplicationBuilder;
use laravel::http::client::{Client, reqwest};
use laravel::http::middleware::{SpoofMethods, TokenMismatch};
use laravel::inertia::props;
use laravel::prelude::*;
use laravel::rate_limit::TooManyAttempts;
use laravel::{Application, inertia, model};
use serde_json::json;

use crate::actions::metrics::{self, PendingCounts};
use crate::actions::setup;
use crate::http::handlers::{invites, joins};
use crate::http::middleware::{HandleInertiaRequests, page_headers};
use crate::models::{TeamPolicy, User};
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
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
            // Following a redirect would carry a webhook's body and its sender's credentials to
            // another address, so a 3xx is the answer and the destination's URL gets fixed instead.
            services.instance(
                Client::new()
                    .user_agent(concat!("Unmissed/", env!("CARGO_PKG_VERSION")))
                    .configure_transport(|transport| transport.redirect(reqwest::redirect::Policy::none())),
            );
        })
        .booted(async |app| crate::config::app_url::check(app.config()))
        .with_ticks(|ticks, _| {
            ticks
                .every(1.seconds(), metrics::flush)
                .name("unmissed:flush-metrics")
                .run_on_shutdown();
            ticks
                .every(1.hours(), setup::announce)
                .name("unmissed:setup-code")
                .immediately()
                .when(|host| host.is_server());
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .routes(routes::ingest::routes)
                .routes(routes::mcp::routes)
                .routes(routes::metrics::routes)
                .routes(routes::oauth::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_errors(|errors, _| {
            errors.dont_flash(["signing_secret", "setup_code"]);
            errors.render(|error: &TooManyAttempts, request, status| {
                let seconds = error.retry_after().as_millis().div_ceil(1_000).max(1);
                if request.path().starts_with("/api/") || request.path() == "/mcp" {
                    let message = format!("Too many requests. Wait {} and try again.", wait(seconds));
                    return Some((status, Json(json!({ "message": message }))).into_response());
                }
                if request.expects_json() {
                    return None;
                }
                let message = too_many_attempts(request, seconds);

                Some(
                    request
                        .inertia()?
                        .render(
                            "Error",
                            props! { error => json!({ "status": status.as_u16(), "message": message }) },
                        )
                        .with_status(status)
                        .into_response(),
                )
            });
            errors.respond(plain_error_page);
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
                web.append(page_headers);
            });
        })
}

/// What a throttled page says, with the same wait as its `Retry-After` header.
fn too_many_attempts(request: &Request, seconds: u128) -> String {
    let wait = wait(seconds);

    if request.route_is(invites::store) {
        format!("That's a lot of invites. Try again in {wait}.")
    } else if request.route_is(joins::create) || request.route_is(joins::store) {
        format!("Too many tries. Wait {wait} and open your invite link again.")
    } else {
        format!("Too many tries. Try again in {wait}.")
    }
}

/// How long to wait, as "1 second" or "3 minutes".
pub(crate) fn wait(seconds: u128) -> String {
    let minutes = seconds.div_ceil(60);
    match seconds {
        1 => "1 second".to_owned(),
        2..60 => format!("{seconds} seconds"),
        _ if minutes == 1 => "1 minute".to_owned(),
        _ => format!("{minutes} minutes"),
    }
}

/// Error pages say what happened and what to do, where the framework shows the status's reason,
/// like "Not Found". JSON keeps its messages for the CLI, and debug mode keeps its debug page.
fn plain_error_page(response: Response, error: &laravel::Error, request: &Request) -> Response {
    let status = response.status();
    if request.expects_json() || (status.is_server_error() && laravel::config().app.debug) {
        return response;
    }
    // Like opening a Docker install at 127.0.0.1 when APP_URL says localhost. A link back to "/"
    // would stay on the address that was refused...
    let (message, home) = if is_untrusted_host(error) {
        let url = laravel::config().app.url.trim_end_matches('/').to_owned();
        (
            format!(
                "Unmissed runs at {url}. Open it there, or set APP_URL to this address. Already there? Have your proxy pass the Host header."
            ),
            url,
        )
    } else {
        let Some(message) = error_message(status, error, request.path()) else {
            return response;
        };
        (message.to_owned(), "/".to_owned())
    };
    let error = json!({ "status": status.as_u16(), "message": message });

    // CSRF protection and the host check run before Inertia, so their pages have no Inertia to render with...
    let mut page = match request.inertia() {
        Some(inertia) => inertia
            .render("Error", props! { error })
            .with_status(status)
            .into_response(),
        None => (status, view("errors.page", data! { error, home })).into_response(),
    };

    // The router's `Allow` and the like still apply to the new page...
    for (name, value) in response.headers() {
        if !page.headers().contains_key(name) {
            page.headers_mut().append(name.clone(), value.clone());
        }
    }

    page
}

fn error_message(status: StatusCode, error: &laravel::Error, path: &str) -> Option<&'static str> {
    match status.as_u16() {
        403 if error.is::<TokenMismatch>() => Some("This page expired. Reload and try again."),
        // A denial that gives its own message keeps it...
        403 if matches!(error.to_string().as_str(), "This action is unauthorized." | "Forbidden") => {
            Some(TeamPolicy::ADMINS_ONLY)
        }
        // People paste a receiving URL into a browser to check it...
        405 if path.starts_with("/in/") => {
            Some("This URL receives webhooks. Send it a POST and it shows up in Unmissed.")
        }
        404 | 405 => Some("This page doesn't exist."),
        500.. => Some("Something went wrong. Try again in a moment."),
        _ => None,
    }
}

/// In production, Laravel refuses a host that isn't `APP_URL`'s, saying only "Bad request.".
fn is_untrusted_host(error: &laravel::Error) -> bool {
    error.status() == StatusCode::BAD_REQUEST && error.to_string().contains("isn't trusted")
}

pub fn create() -> Application {
    configure().create()
}
