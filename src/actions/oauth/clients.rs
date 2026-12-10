//! Who an app is. Apps name themselves with a Client ID Metadata Document: their `client_id` is
//! an https URL serving their name and redirect URIs. The `unmissed` CLI is known ahead of time,
//! so it needs no document. Dynamic Client Registration is deprecated in the MCP spec, and isn't
//! offered.

use std::net::{IpAddr, SocketAddr};

use laravel::cache;
use laravel::http::client::{self, reqwest};
use laravel::prelude::*;
use laravel::stream::StreamExt;
use serde::{Deserialize, Serialize};

use crate::models::OauthToken;

/// The `unmissed` CLI's client ID. It signs in through a loopback redirect, on any port.
pub const CLI: &str = "unmissed-cli";
const CLI_NAME: &str = "Unmissed CLI";
/// The CLI's redirect path, at `http://127.0.0.1:<port>`, `http://[::1]:<port>` or
/// `http://localhost:<port>`.
pub const CLI_CALLBACK: &str = "/callback";

/// Metadata documents are a few hundred bytes; anything much bigger isn't one.
const MAX_DOCUMENT: usize = 16 * 1024;
const DEFAULT_CACHE_SECONDS: i64 = 5 * 60;
const MAX_CACHE_SECONDS: i64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    pub name: String,
    redirect_uris: Vec<String>,
}

/// The parts of a metadata document that matter here.
#[derive(Deserialize)]
struct Document {
    client_id: String,
    client_name: Option<String>,
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
}

impl Client {
    /// Whether the app registered this redirect URI. On loopback the port may differ, since a
    /// local app takes whatever port is free (RFC 8252).
    pub fn allows(&self, redirect_uri: &str) -> bool {
        let Some(asked) = allowed_redirect(redirect_uri) else {
            return false;
        };

        if self.id == CLI {
            return is_loopback(&asked) && asked.path() == CLI_CALLBACK && asked.query().is_none();
        }

        self.redirect_uris.iter().any(|registered| {
            let Some(mut registered) = allowed_redirect(registered) else {
                return false;
            };
            if is_loopback(&registered) && is_loopback(&asked) {
                let _ = registered.set_port(asked.port());
            }
            registered == asked
        })
    }

    /// The redirect URI when the app left it out and registered only one.
    pub fn only_redirect(&self) -> Option<&str> {
        match self.redirect_uris.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }
}

/// The app with this `client_id`, or what to tell the person when it can't be used.
pub async fn find(client_id: &str) -> laravel::Result<Result<Client, String>> {
    if client_id == CLI {
        return Ok(Ok(Client {
            id: CLI.to_owned(),
            name: CLI_NAME.to_owned(),
            redirect_uris: Vec::new(),
        }));
    }
    let Some(url) = document_url(client_id) else {
        return Ok(Err(
            "This app didn't say who it is in a way Unmissed accepts. Ask its makers to use a client ID metadata document."
                .to_owned(),
        ));
    };

    let key = format!("oauth:client:{}", OauthToken::hash(client_id));
    if let Some(client) = cache::get::<Client>(&key).await? {
        return Ok(Ok(client));
    }

    let Some((document, seconds)) = fetch(&url).await else {
        return Ok(Err(format!(
            "Couldn't read this app's details from {}. Try again, or ask its makers to check them.",
            url.host_str().unwrap_or_default()
        )));
    };
    let client = match client(client_id, document) {
        Ok(client) => client,
        Err(message) => return Ok(Err(message)),
    };
    if seconds > 0 {
        cache::put(&key, &client, seconds.seconds()).await?;
    }

    Ok(Ok(client))
}

/// A redirect URI Unmissed sends people to: https anywhere, or plain http only on loopback.
pub fn allowed_redirect(uri: &str) -> Option<url::Url> {
    let url = url::Url::parse(uri).ok()?;
    let allowed = match url.scheme() {
        "https" => url.host().is_some(),
        "http" => is_loopback(&url),
        _ => false,
    };

    (allowed && url.fragment().is_none() && url.username().is_empty() && url.password().is_none()).then_some(url)
}

pub fn is_loopback(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => domain == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// A `client_id` that can be a metadata document's URL: https, with a path, and a name rather
/// than an address, so the request can only go where public DNS points it.
fn document_url(client_id: &str) -> Option<url::Url> {
    let url = url::Url::parse(client_id).ok()?;
    let named = matches!(url.host(), Some(url::Host::Domain(domain)) if domain.contains('.'));
    let dotted = client_id.split('/').any(|segment| segment == "." || segment == "..");

    (url.scheme() == "https"
        && named
        && !dotted
        && url.path() != "/"
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

/// The document, and how many seconds its `Cache-Control` lets it be kept. `None` when it can't
/// be read, so the person sees one plain message whatever went wrong.
async fn fetch(url: &url::Url) -> Option<(Document, i64)> {
    let response = client::get(url.as_str())
        .accept_json()
        .timeout(5.seconds())
        .configure_transport(|transport| {
            transport
                .redirect(reqwest::redirect::Policy::none())
                // A proxy would look the name up itself, past the check on where it points.
                .no_proxy()
                .dns_resolver(PublicOnly)
        })
        .stream()
        .await
        .ok()?;
    if !response.successful() {
        return None;
    }
    let seconds = cache_seconds(response.header("cache-control"));

    let mut body = Vec::new();
    let mut chunks = response.chunks();
    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(&chunk.ok()?);
        if body.len() > MAX_DOCUMENT {
            return None;
        }
    }

    Some((serde_json::from_slice(&body).ok()?, seconds))
}

fn client(client_id: &str, document: Document) -> Result<Client, String> {
    if document.client_id != client_id {
        return Err("This app's details are for a different app. Ask its makers to check them.".to_owned());
    }
    if document
        .token_endpoint_auth_method
        .as_deref()
        .is_some_and(|method| method != "none")
    {
        return Err(
            "This app wants to sign in with a secret, which Unmissed doesn't support. Ask its makers about a public client."
                .to_owned(),
        );
    }
    let name = document
        .client_name
        .map(|name| name.trim().chars().take(100).collect::<String>())
        .filter(|name| !name.is_empty())
        .ok_or("This app didn't give its name. Ask its makers to add one.")?;
    if document.redirect_uris.is_empty() || document.redirect_uris.len() > 20 {
        return Err("This app didn't list where to send you back. Ask its makers to add it.".to_owned());
    }

    Ok(Client {
        id: client_id.to_owned(),
        name,
        redirect_uris: document.redirect_uris,
    })
}

fn cache_seconds(cache_control: Option<&str>) -> i64 {
    let Some(cache_control) = cache_control else {
        return DEFAULT_CACHE_SECONDS;
    };
    let directives: Vec<&str> = cache_control.split(',').map(str::trim).collect();
    if directives
        .iter()
        .any(|directive| matches!(directive.to_ascii_lowercase().as_str(), "no-store" | "no-cache"))
    {
        return 0;
    }

    directives
        .iter()
        .find_map(|directive| {
            directive
                .to_ascii_lowercase()
                .strip_prefix("max-age=")?
                .parse::<i64>()
                .ok()
        })
        .map_or(DEFAULT_CACHE_SECONDS, |seconds| seconds.clamp(0, MAX_CACHE_SECONDS))
}

/// Resolves names only to public addresses, so an app can't make Unmissed fetch from its own
/// network. Doing it in the resolver checks the address the request actually connects to.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|address| is_public(address.ip()))
                .collect();
            if addresses.is_empty() {
                return Err(format!("{host} has no public address").into());
            }

            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_documentation()
                || ip.is_multicast()
                || a == 0
                || a >= 240
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (18..20).contains(&b)))
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => is_public(IpAddr::V4(ip)),
            None => {
                let segments = ip.segments();
                let first = segments[0];
                !(ip.is_loopback()
                    || ip.is_unspecified()
                    || ip.is_multicast()
                    || (first & 0xfe00) == 0xfc00
                    || (first & 0xffc0) == 0xfe80
                    || (first & 0xffc0) == 0xfec0
                    || first == 0x2001 && segments[1] == 0x0db8
                    // These carry or translate to an IPv4 address, which may be a private one:
                    // IPv4-compatible, NAT64, Teredo and 6to4...
                    || segments[..6] == [0; 6]
                    || segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0]
                    || segments[..3] == [0x64, 0xff9b, 1]
                    || first == 0x2001 && segments[1] == 0
                    || first == 0x2002
                    || segments[..4] == [0x100, 0, 0, 0])
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_are_https_or_loopback_http() {
        for uri in [
            "https://app.example.com/callback",
            "http://127.0.0.1:4567/callback",
            "http://[::1]:80/callback",
            "http://localhost:9999/cb",
        ] {
            assert!(allowed_redirect(uri).is_some(), "{uri} should be allowed");
        }
        for uri in [
            "http://app.example.com/callback",
            "http://192.168.1.5/callback",
            "http://localhost.evil.test/callback",
            "cursor://callback",
            "https://app.example.com/callback#fragment",
            "https://user:pass@app.example.com/callback",
        ] {
            assert!(allowed_redirect(uri).is_none(), "{uri} should be refused");
        }
    }

    #[test]
    fn loopback_redirects_may_change_port_but_nothing_else() {
        let client = Client {
            id: "https://app.example.com/client.json".to_owned(),
            name: "App".to_owned(),
            redirect_uris: vec![
                "http://127.0.0.1/callback".to_owned(),
                "https://app.example.com/done".to_owned(),
            ],
        };

        assert!(client.allows("http://127.0.0.1:51234/callback"));
        assert!(client.allows("https://app.example.com/done"));
        assert!(!client.allows("http://127.0.0.1:51234/other"));
        assert!(!client.allows("http://localhost:51234/callback"));
        assert!(!client.allows("https://app.example.com:8443/done"));
        assert!(!client.allows("https://app.example.com/done?next=/"));
    }

    #[test]
    fn metadata_documents_live_at_named_https_urls() {
        assert!(document_url("https://app.example.com/oauth/client.json").is_some());
        for client_id in [
            "http://app.example.com/client.json",
            "https://app.example.com",
            "https://127.0.0.1/client.json",
            "https://localhost/client.json",
            "https://app.example.com/a/../client.json",
            "my-client",
        ] {
            assert!(document_url(client_id).is_none(), "{client_id} should be refused");
        }
    }

    #[test]
    fn private_addresses_are_never_fetched() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::a00:1",
            "fec0::1",
            "::7f00:1",
            "100::1",
            "2001::a9fe:a9fe",
            "2002:a9fe:a9fe::1",
        ] {
            assert!(!is_public(ip.parse().expect("an address")), "{ip} should be refused");
        }
        assert!(is_public("93.184.216.34".parse().expect("an address")));
        assert!(is_public("2606:4700::1111".parse().expect("an address")));
        assert!(is_public("2001:4860:4860::8888".parse().expect("an address")));
    }

    #[test]
    fn documents_are_cached_as_their_headers_say() {
        assert_eq!(cache_seconds(None), DEFAULT_CACHE_SECONDS);
        assert_eq!(cache_seconds(Some("public, max-age=600")), 600);
        assert_eq!(cache_seconds(Some("max-age=999999999")), MAX_CACHE_SECONDS);
        assert_eq!(cache_seconds(Some("no-store")), 0);
    }
}
