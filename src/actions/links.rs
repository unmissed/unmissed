/// `route` on `APP_URL` rather than whatever origin the request came in on. Behind a TLS proxy
/// that isn't trusted, that would be `http://`, and a token in the link would cross the network in
/// the clear.
pub fn on_app_url(route: &str) -> String {
    let origin = laravel::url::to("/");
    let path = route.strip_prefix(origin.trim_end_matches('/')).unwrap_or(route);

    format!("{}{path}", laravel::config().app.url.trim_end_matches('/'))
}
