use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::SpoofMethods;
use laravel::prelude::*;
use laravel::{Application, inertia, model};

use crate::actions::metrics::{self, PendingCounts};
use crate::http::middleware::{HandleInertiaRequests, same_origin_referrer};
use crate::models::User;
use crate::routes;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_schema(laravel::db::schema!("database/schema"))
        .with_logging(|logging, config| {
            if let Some(provider) = crate::telemetry::provider(config) {
                logging.tracer_provider(provider);
            }
        })
        .with_services(|services| {
            services.instance(PendingCounts::default());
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
        })
        .with_middleware(|middleware, _| {
            // A webhook's method is whatever the sender used. A `_method` field or override header
            // must never turn a signed POST into a PATCH, and the app's own forms send real methods.
            middleware.remove::<SpoofMethods>();
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
                web.append(same_origin_referrer);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
