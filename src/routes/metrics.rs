use laravel::prelude::*;

use crate::http::handlers::metrics;

pub fn routes(route: &mut Router) {
    route.get("/metrics", metrics::show);
}
