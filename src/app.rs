use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::SpoofMethods;
use laravel::{Application, inertia, model};

use crate::http::middleware::{HandleInertiaRequests, same_origin_referrer};
use crate::models::User;
use crate::routes;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_schema(laravel::db::schema!("database/schema"))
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
