use laravel::http::Method;
use laravel::http::middleware::LimitBody;
use laravel::prelude::*;

use crate::http::handlers::ingest;

pub fn routes(route: &mut Router) {
    route
        .on(
            &[Method::POST, Method::PUT, Method::PATCH],
            "/in/{source:token}",
            ingest::store,
        )
        .middleware(LimitBody::megabytes(25));
}
