use std::net::IpAddr;

use laravel::config::{Config, Section};

/// Unmissed signs people in, issues OAuth tokens and serves MCP at `APP_URL`, so over plain http
/// on a real host all of that crosses the network in the clear.
#[derive(Debug, Clone, Section)]
pub struct AppUrl {
    /// For a trusted network that can't have https, like a homelab on a LAN address.
    #[env("ALLOW_HTTP_APP_URL", default = false)]
    pub allow_http: bool,
}

/// Stops startup when `APP_URL` isn't a web address, or is plain http on a host other than this
/// machine, unless `ALLOW_HTTP_APP_URL` says to run anyway.
pub fn check(config: &Config) -> laravel::Result<()> {
    let url = config.app.url.trim_end_matches('/');
    let parsed = url::Url::parse(url).ok().filter(|parsed| parsed.host().is_some());

    match parsed.as_ref().map(url::Url::scheme) {
        Some("https") => Ok(()),
        Some("http") if parsed.as_ref().is_some_and(is_this_machine) => Ok(()),
        Some("http") if config.section::<AppUrl>().allow_http => {
            tracing::warn!(
                "APP_URL is {url}, plain http, and ALLOW_HTTP_APP_URL is on. Sign-ins and tokens cross the network unencrypted, so only do this on a network you trust."
            );
            Ok(())
        }
        Some("http") => Err(laravel::Error::msg(format!(
            "APP_URL is {url}, which is plain http. Set APP_URL to the https address people use. HTTPS that ends at a reverse proxy is fine. On a trusted network without https, set ALLOW_HTTP_APP_URL=true instead."
        ))),
        _ => Err(laravel::Error::msg(format!(
            "APP_URL is {url}, which isn't a web address. Set APP_URL to the https address people use, like https://hooks.example.com."
        ))),
    }
}

/// `localhost`, a `*.localhost` name such as a Porch dev URL, or a loopback address.
fn is_this_machine(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.');
            domain == "localhost" || domain.ends_with(".localhost")
        }
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    }
}
