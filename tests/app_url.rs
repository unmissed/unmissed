use laravel::Application;

fn app_at(url: &str, allow_http: &str) -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_URL", url),
            ("ALLOW_HTTP_APP_URL", allow_http),
            ("OTEL_SDK_DISABLED", "true"),
            ("SESSION_DRIVER", "memory"),
        ])
        .create()
}

#[laravel::test]
async fn https_and_this_machine_start() {
    for url in [
        "https://hooks.example.com",
        "https://192.168.1.10",
        "http://localhost:8080",
        "http://127.0.0.1:8000",
        "http://[::1]:8080",
        "http://unmissed.localhost:7462",
        "http://feat-x.unmissed.localhost:7462",
    ] {
        let booted = app_at(url, "false").boot().await;

        assert!(booted.is_ok(), "{url}: {booted:?}");
    }
}

#[laravel::test]
async fn plain_http_on_a_real_host_stops_startup() {
    for url in [
        "http://hooks.example.com",
        "http://192.168.1.10:8080",
        "http://localhost.example.com",
    ] {
        let error = app_at(url, "false").boot().await.unwrap_err();

        assert!(
            error.to_string().contains(&format!(
                "APP_URL is {url}, which is plain http. Set APP_URL to the https address people use. HTTPS that ends at a reverse proxy is fine. On a trusted network without https, set ALLOW_HTTP_APP_URL=true instead."
            )),
            "{error}"
        );
    }
}

#[laravel::test]
async fn a_trusted_network_can_opt_in_to_plain_http() {
    let booted = app_at("http://192.168.1.10:8080", "true").boot().await;

    assert!(booted.is_ok(), "{booted:?}");
}

#[laravel::test]
async fn an_app_url_that_isnt_a_web_address_stops_startup() {
    for (url, allow_http) in [
        ("hooks.example.com", "false"),
        ("hooks.example.com:8080", "false"),
        ("localhost:8080", "false"),
        ("http://hooks.example.com:65536", "false"),
        ("ftp://hooks.example.com", "false"),
        ("hooks.example.com:8080", "true"),
    ] {
        let error = app_at(url, allow_http).boot().await.unwrap_err();

        assert!(
            error.to_string().contains(&format!(
                "APP_URL is {url}, which isn't a web address. Set APP_URL to the https address people use, like https://hooks.example.com."
            )),
            "{error}"
        );
    }
}
