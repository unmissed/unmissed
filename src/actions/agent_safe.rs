//! How webhooks are shown outside the app, to API clients and agents. A webhook's body is
//! untrusted text from whoever sent it, so it comes short by default and never as instructions,
//! and anything that looks like a credential stays hidden.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;

use crate::actions::webhooks::HIDDEN;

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

/// A destination's URL without what tends to hold secrets: credentials and the query string.
pub fn url(url: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(url) else {
        return "(not a valid URL)".to_owned();
    };
    let had_query = parsed.query().is_some();
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.set_query(None);
    parsed.set_fragment(None);

    if had_query {
        format!("{parsed}?…")
    } else {
        parsed.to_string()
    }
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
    fn urls_lose_their_credentials_and_query() {
        assert_eq!(
            url("https://user:pass@app.test/hooks?token=abc"),
            "https://app.test/hooks?…"
        );
        assert_eq!(url("https://app.test/hooks"), "https://app.test/hooks");
    }
}
