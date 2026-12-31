//! How webhooks are shown outside the app, to API clients and agents. A webhook's body is
//! untrusted text from whoever sent it, so it comes short by default and never as instructions,
//! and anything that looks like a credential stays hidden.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;

use crate::actions::deliveries::MAX_STORED_RESPONSE;
use crate::actions::webhooks::HIDDEN;
use crate::actions::{filters, links, signatures};
use crate::models::{Connection, FilterOn, Source};

/// How much of a body comes back unless the full body is asked for.
pub const SHORT_BODY: usize = 4 * 1024;

/// Header names, in lowercase, that hold credentials or signatures, in whole or in part.
const SENSITIVE: [&str; 13] = [
    "auth",
    "token",
    "secret",
    "signature",
    "password",
    "passwd",
    "api-key",
    "apikey",
    "hmac",
    "cookie",
    "credential",
    "session",
    "private",
];

/// A body as text when it's UTF-8, or else base64, with whether it was cut short.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Body {
    pub encoding: Encoding,
    pub content: String,
    /// The whole body's size in bytes.
    pub size: usize,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    Text,
    Base64,
}

/// The first [`SHORT_BODY`] bytes of a body, or all of it when `full`.
pub fn body(bytes: &[u8], full: bool) -> Body {
    let limit = if full { bytes.len() } else { SHORT_BODY.min(bytes.len()) };

    match std::str::from_utf8(bytes) {
        Ok(text) => {
            let end = text.floor_char_boundary(limit);
            Body {
                encoding: Encoding::Text,
                content: text[..end].to_owned(),
                size: bytes.len(),
                truncated: end < bytes.len(),
            }
        }
        Err(_) => Body {
            encoding: Encoding::Base64,
            content: STANDARD.encode(&bytes[..limit]),
            size: bytes.len(),
            truncated: limit < bytes.len(),
        },
    }
}

/// The headers in order, with any that look like credentials or signatures hidden, and the one the
/// source checks its signature in, whatever it's called.
pub fn headers(headers: Vec<(String, String)>, signature_header: Option<&str>) -> Vec<(String, String)> {
    headers
        .into_iter()
        .map(|(name, value)| {
            if is_sensitive(&name) || signature_header.is_some_and(|header| header.eq_ignore_ascii_case(&name)) {
                (name, HIDDEN.to_owned())
            } else {
                (name, value)
            }
        })
        .collect()
}

pub fn is_sensitive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();

    SENSITIVE.iter().any(|part| name.contains(part)) || name.ends_with("-sig")
}

/// [`is_sensitive`] as SQL `LIKE` patterns for a lowercased header name.
pub fn sensitive_patterns() -> Vec<String> {
    SENSITIVE
        .iter()
        .map(|part| format!("%{part}%"))
        .chain(["%-sig".to_owned()])
        .collect()
}

/// Whether a connection's filter matches a header holding a credential, so its values stay hidden
/// in the API, to agents and in the audit log. Broader than for headers, since any key counts:
/// a hidden value costs little, a leaked secret a lot.
pub fn filters_on_secret(connection: &Connection, source: &Source) -> bool {
    let Some(field) = connection.filter_field.as_deref() else {
        return false;
    };

    connection.filter_on == Some(FilterOn::Header)
        && (connection.filter_is_secret
            || is_sensitive(field)
            || field.to_ascii_lowercase().contains("key")
            || source
                .signature_header
                .as_deref()
                .is_some_and(|header| header.eq_ignore_ascii_case(field))
            || matches_secret(connection, source))
}

/// Whether a filter matches the secret a source sends in a header, like one left on the header's
/// old name after it was renamed.
fn matches_secret(connection: &Connection, source: &Source) -> bool {
    let (Some(_), Some(values)) = (source.secret_header(), connection.filter_values.as_deref()) else {
        return false;
    };
    let Some(secret) = source.secret().readable().filter(|secret| !secret.is_empty()) else {
        return false;
    };

    filters::patterns(values)
        .into_iter()
        .any(|pattern| signatures::same_secret(&secret, pattern.trim_start_matches('!')))
}

/// A connection's filter values as the API shows them: [`HIDDEN`] when they're a credential.
pub fn filter_values(connection: &Connection, source: &Source) -> Option<String> {
    let values = connection.filter_values.as_ref()?;

    Some(if filters_on_secret(connection, source) {
        HIDDEN.to_owned()
    } else {
        values.clone()
    })
}

/// A destination's URL as agents see it: the host only, as the audit log keeps it. Paths and
/// queries often hold tokens, like a Slack incoming webhook's, and the destination's id tells
/// apart two on the same host.
pub fn url(url: &str) -> String {
    links::masked(url)
}

/// What a destination answered, with the URL it was sent to cut out, since an app's error page can
/// echo it: Express answers `Cannot POST /hooks/<token>`. A stored answer stops at
/// [`MAX_STORED_RESPONSE`] characters, so a URL cut off at its end goes too.
pub fn response(text: &str, url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return text.to_owned();
    };
    let path = parsed.path();
    let with_query = match parsed.query() {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    // Each with how much of it has to be there to give something away, when it's cut off: the full
    // URL once it reaches the path, since its host shows anyway.
    let host_start = url.find("://").map_or(0, |at| at + 3);
    let origin = url[host_start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |at| host_start + at);
    let mut replacements = vec![(url.to_owned(), links::masked(url), origin + 2)];
    if with_query != "/" {
        replacements.push((with_query, "/…".to_owned(), 2));
    }
    if path != "/" {
        replacements.push((path.to_owned(), "/…".to_owned(), 2));
    }

    let mut text = text.to_owned();
    for (secret, shown, _) in &replacements {
        text = text.replace(secret, shown);
    }
    if text.chars().count() >= MAX_STORED_RESPONSE {
        for (secret, shown, least) in &replacements {
            let cut = (*least..secret.len())
                .rev()
                .filter(|&end| secret.is_char_boundary(end))
                .find(|&end| text.ends_with(&secret[..end]));
            if let Some(end) = cut {
                text.truncate(text.len() - end);
                text.push_str(shown);
                break;
            }
        }
    }

    text
}

/// An error from sending a webhook, with any URL in it cut down to its host, since an error like
/// "the HTTP request to https://..." repeats the destination's whole address.
pub fn error(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            let trimmed = word
                .trim_start_matches(['(', '<', '"', '\'', '`'])
                .trim_end_matches([':', ',', '.', ')', '>', '"', '\'', '`']);
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                word.replacen(trimmed, &links::masked(trimmed), 1)
            } else {
                word.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_bodies_stop_at_a_character_boundary() {
        let text = "é".repeat(SHORT_BODY);
        let short = body(text.as_bytes(), false);

        assert_eq!(short.encoding, Encoding::Text);
        assert!(short.truncated);
        assert!(short.content.len() <= SHORT_BODY);
        assert_eq!(short.size, text.len());
        assert!(!body(text.as_bytes(), true).truncated);
    }

    #[test]
    fn binary_bodies_are_base64() {
        let shown = body(&[0xff, 0xfe, 0x00], false);

        assert_eq!(shown.encoding, Encoding::Base64);
        assert_eq!(shown.content, "//4A");
        assert!(!shown.truncated);
    }

    #[test]
    fn credentials_and_signatures_are_hidden() {
        for name in [
            "Authorization",
            "cookie",
            "stripe-signature",
            "mercury-signature",
            "x-hub-signature-256",
            "x-shopify-hmac-sha256",
            "x-api-key",
            "x-webhook-secret",
            "x-auth-token",
            "x-twilio-sig",
        ] {
            assert!(is_sensitive(name), "{name} should be hidden");
        }
        for name in ["content-type", "user-agent", "x-github-event", "idempotency-key"] {
            assert!(!is_sensitive(name), "{name} should be shown");
        }
    }

    #[test]
    fn urls_keep_only_their_host() {
        assert_eq!(url("https://user:pass@app.test/hooks?token=abc"), "https://app.test/…");
        assert_eq!(
            url("https://hooks.slack.test/services/T0/B0/secret"),
            "https://hooks.slack.test/…"
        );
        assert_eq!(url("https://app.test"), "https://app.test");
    }

    #[test]
    fn responses_lose_the_url_they_echo() {
        let url = "https://app.test/hooks/s3cr3t?key=abc";

        assert_eq!(response("Cannot POST /hooks/s3cr3t", url), "Cannot POST /…");
        assert_eq!(
            response("Not found: https://app.test/hooks/s3cr3t?key=abc", url),
            "Not found: https://app.test/…"
        );
        assert_eq!(response("GET /hooks/s3cr3t?key=abc failed", url), "GET /… failed");
        assert_eq!(response("Bad gateway", url), "Bad gateway");
        assert_eq!(response("ok /", "https://app.test/"), "ok /");

        let cut = format!("{}Cannot POST /hooks/s3", "x".repeat(MAX_STORED_RESPONSE - 20));
        assert_eq!(
            response(&cut, url),
            format!("{}Cannot POST /…", "x".repeat(MAX_STORED_RESPONSE - 20))
        );
    }

    #[test]
    fn errors_lose_the_paths_of_their_urls() {
        assert_eq!(
            error("the HTTP request to https://app.test/hooks/secret failed: timed out"),
            "the HTTP request to https://app.test/… failed: timed out"
        );
        assert_eq!(
            error("error sending request for url (https://app.test/hooks/secret): refused"),
            "error sending request for url (https://app.test/…): refused"
        );
        assert_eq!(
            error("builder error for url `https://app.test:99999/hooks/secret`"),
            "builder error for url `(not a valid URL)`"
        );
        assert_eq!(error("connection refused"), "connection refused");
    }
}
