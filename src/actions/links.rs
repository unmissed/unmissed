/// `route` on `APP_URL` rather than whatever origin the request came in on. Behind a TLS proxy
/// that isn't trusted, that would be `http://`, and a token in the link would cross the network in
/// the clear.
pub fn on_app_url(route: &str) -> String {
    let origin = laravel::url::to("/");
    let path = route.strip_prefix(origin.trim_end_matches('/')).unwrap_or(route);

    format!("{}{path}", laravel::config().app.url.trim_end_matches('/'))
}

/// A URL as a dry run or the audit log shows it: just where it goes. Paths, queries and
/// credentials often hold secrets, and a dry run's output tends to get pasted into chats and tickets.
pub fn masked(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return "(not a valid URL)".to_owned();
    };

    let port = parsed.port().map(|port| format!(":{port}")).unwrap_or_default();
    let cut = parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some();
    let rest = if cut { "/…" } else { "" };

    format!(
        "{}://{}{port}{rest}",
        parsed.scheme(),
        parsed.host_str().unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::masked;

    #[test]
    fn the_dry_run_shows_only_where_a_destination_goes() {
        assert_eq!(
            masked("https://user:pass@app.test:8443/hooks/token?key=secret"),
            "https://app.test:8443/…"
        );
        assert_eq!(masked("https://app.test/?secret-token"), "https://app.test/…");
        assert_eq!(masked("https://user:secret@app.test/"), "https://app.test/…");
        assert_eq!(masked("https://app.test/#private"), "https://app.test/…");
        assert_eq!(masked("https://app.test"), "https://app.test");
        assert_eq!(masked("not a url"), "(not a valid URL)");
    }
}
