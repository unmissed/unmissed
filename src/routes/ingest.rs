use laravel::http::Method;
use laravel::http::middleware::{LimitBody, LimitUploads};
use laravel::prelude::*;

use crate::http::handlers::ingest;
use crate::http::middleware::keep_multipart_bytes;

pub fn routes(route: &mut Router) {
    route
        .on(
            &[Method::POST, Method::PUT, Method::PATCH],
            "/in/{source:token}",
            ingest::store,
        )
        .middleware(LimitBody::megabytes(25))
        // Checked against Content-Length before the multipart body is kept as bytes...
        .middleware(LimitUploads::megabytes(25))
        .middleware(keep_multipart_bytes);
    route.get("/in/{source:token}", ingest::show);
}
