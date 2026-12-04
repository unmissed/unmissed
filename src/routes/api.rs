use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::http::guards::ApiTokens;
use crate::http::handlers::api::sources;

pub fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<ApiTokens>()).group(|route| {
        route.get("/sources", sources::index);
        route.get("/sources/{source}/stream", sources::stream::show);
    });

    route.fallback(async || laravel::abort(404));
}
