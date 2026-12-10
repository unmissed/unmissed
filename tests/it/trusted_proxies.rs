use laravel::Application;

fn app_trusting(proxies: &str) -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_URL", "https://hooks.example.com"),
            ("TRUSTED_PROXIES", proxies),
            ("OTEL_SDK_DISABLED", "true"),
            ("SESSION_DRIVER", "memory"),
        ])
        .create()
}

#[laravel::test]
async fn addresses_and_networks_start() {
    for proxies in [
        "",
        " ",
        "*",
        "10.0.0.1",
        "10.0.0.1, 192.168.0.0/16",
        "10.0.0.1,",
        ",10.0.0.1,,172.16.0.0/12, ",
        "::1, fd00::/8",
    ] {
        let booted = app_trusting(proxies).boot().await;

        assert!(booted.is_ok(), "{proxies:?}: {booted:?}");
    }
}

#[laravel::test]
async fn an_entry_that_isnt_an_address_stops_startup() {
    for (proxies, invalid) in [
        ("proxy.internal", "proxy.internal"),
        ("10.0.0.1, nope", "nope"),
        ("10.0.0.0/33", "10.0.0.0/33"),
        ("10.0.0.1;10.0.0.2", "10.0.0.1;10.0.0.2"),
    ] {
        let error = app_trusting(proxies).boot().await.unwrap_err();

        assert!(
            error.to_string().contains(&format!(
                "TRUSTED_PROXIES has `{invalid}`, which isn't an IP address or network. Use addresses like 10.0.0.1 or networks like 10.0.0.0/8, separated by commas, or * to trust whichever proxy calls Unmissed."
            )),
            "{proxies:?}: {error}"
        );
    }
}
