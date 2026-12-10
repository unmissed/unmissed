use std::net::IpAddr;

use laravel::config::{Config, Section};

/// Behind a proxy every visitor shares its address, so rate limits would too. Trusting it is
/// opt-in: a trusted proxy's `X-Forwarded-For` decides who the visitor is.
#[derive(Debug, Clone, Section)]
pub struct Proxies {
    /// Comma-separated addresses or networks, like `10.0.0.0/8`, or `*` for whichever proxy calls.
    #[env("TRUSTED_PROXIES")]
    pub trusted: Option<String>,
}

impl Proxies {
    /// The entries, without the empty ones a trailing or doubled comma leaves.
    pub fn list(&self) -> Vec<&str> {
        self.trusted
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|proxy| !proxy.is_empty())
            .collect()
    }
}

/// Stops startup when an entry in `TRUSTED_PROXIES` isn't an address or network, rather than
/// trusting none of them and limiting every visitor as one.
pub fn check(config: &Config) -> laravel::Result<()> {
    let proxies = config.section::<Proxies>();

    match proxies.list().into_iter().find(|proxy| !is_valid(proxy)) {
        Some(invalid) => Err(laravel::Error::msg(format!(
            "TRUSTED_PROXIES has `{invalid}`, which isn't an IP address or network. Use addresses like 10.0.0.1 or networks like 10.0.0.0/8, separated by commas, or * to trust whichever proxy calls Unmissed."
        ))),
        None => Ok(()),
    }
}

/// What the framework accepts: `*`, an address, or a network.
fn is_valid(proxy: &str) -> bool {
    proxy == "*" || proxy.parse::<IpAddr>().is_ok() || proxy.parse::<ipnet::IpNet>().is_ok()
}
