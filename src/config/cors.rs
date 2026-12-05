use laravel::config;
use laravel::config::cors::{Allowed, Cors};
use laravel::http::header;
use laravel::time::ToSpan;

#[config::section]
fn cors() -> Cors {
    Cors {
        // Browser-based apps discover the server and trade codes for tokens from their own origin.
        paths: vec!["api/*".to_owned(), "oauth/token".to_owned(), ".well-known/*".to_owned()],
        methods: Allowed::Any,
        origins: Allowed::Any,
        origin_patterns: Vec::new(),
        headers: Allowed::Any,
        // So an app can read where to sign in, or which scope it's missing.
        exposed_headers: vec![header::WWW_AUTHENTICATE],
        max_age: Some(0.seconds().into()),
        credentials: false,
    }
}
