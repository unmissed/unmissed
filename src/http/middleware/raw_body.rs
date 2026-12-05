use std::fmt;

use laravel::http::HeaderMap;
use laravel::http::header::{self, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

/// The `Content-Type` a webhook arrived with, before [`keep_raw_body`] hid it.
#[derive(Clone)]
pub struct OriginalContentType(pub HeaderValue);

impl OriginalContentType {
    /// Refuses a JSON body that doesn't parse, as Laravel would have. An empty body is fine.
    pub fn check(&self, body: &[u8]) -> laravel::Result<()> {
        let is_json = self.0.to_str().ok().and_then(ParsedKind::of) == Some(ParsedKind::Json);
        if !is_json || body.is_empty() {
            return Ok(());
        }

        serde_json::from_slice::<WellFormed>(body)
            .map(|_| ())
            .map_err(|error| laravel::abort_with(StatusCode::BAD_REQUEST, format!("Invalid JSON body: {error}")))
    }
}

/// Keeps a webhook's body exactly as sent, and only as limited as `LimitBody` says. Laravel would
/// otherwise parse a JSON or form body, refusing ones with more fields or longer keys than an
/// app's own forms need, and split a multipart form, saving its files to disk and losing the
/// bytes the sender signed and the destination expects.
///
/// The handler still refuses JSON that doesn't parse, with [`OriginalContentType::check`].
/// Conflicting `Content-Type` headers are refused here: Laravel, the signature check and the
/// destination could each read the body as a different type.
#[middleware]
pub async fn keep_raw_body(request: Request, next: Next) -> laravel::Result<Response> {
    if conflicting_content_types(request.headers()) {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Send a single Content-Type header." })),
        )
            .into_response());
    }

    if request.header(header::CONTENT_TYPE).and_then(ParsedKind::of).is_none() {
        return Ok(next.run(request).await);
    }

    let mut request = request.into_http();
    let original = request.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Some(original) = original {
        request.extensions_mut().insert(OriginalContentType(original));
    }

    Ok(next.run(Request::from_http(request)).await)
}

/// The bodies Laravel would parse rather than leave as bytes.
#[derive(PartialEq)]
enum ParsedKind {
    Json,
    Form,
}

impl ParsedKind {
    fn of(content_type: &str) -> Option<Self> {
        let media_type = content_type.split(';').next()?.trim().to_ascii_lowercase();
        match media_type.as_str() {
            "application/json" => Some(Self::Json),
            json if json.ends_with("+json") => Some(Self::Json),
            "application/x-www-form-urlencoded" | "multipart/form-data" => Some(Self::Form),
            _ => None,
        }
    }
}

/// Any JSON value, walked without keeping it. Unlike `IgnoredAny`, it decodes every string and
/// number and keeps serde_json's depth limit, so it refuses what Laravel's parser refused.
struct WellFormed;

impl<'de> Deserialize<'de> for WellFormed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for WellFormed {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("any JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<Self, Self>()?.is_some() {}
        Ok(self)
    }
}

fn conflicting_content_types(headers: &HeaderMap) -> bool {
    let mut content_types = headers.get_all(header::CONTENT_TYPE).iter();
    let first = content_types.next();
    content_types.any(|other| Some(other) != first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(content_types: &[&'static str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for content_type in content_types {
            headers.append(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
        }
        headers
    }

    #[test]
    fn only_differing_content_types_conflict() {
        assert!(conflicting_content_types(&with(&[
            "multipart/form-data; boundary=a",
            "application/json"
        ])));
        assert!(!conflicting_content_types(&with(&[
            "application/json",
            "application/json"
        ])));
        assert!(!conflicting_content_types(&with(&["application/json"])));
        assert!(!conflicting_content_types(&with(&[])));
    }

    #[test]
    fn only_bodies_laravel_parses_are_kept_raw() {
        assert!(ParsedKind::of("Application/JSON; charset=utf-8") == Some(ParsedKind::Json));
        assert!(ParsedKind::of("application/vnd.api+json") == Some(ParsedKind::Json));
        assert!(ParsedKind::of("application/x-www-form-urlencoded") == Some(ParsedKind::Form));
        assert!(ParsedKind::of("multipart/form-data; boundary=a") == Some(ParsedKind::Form));
        assert!(ParsedKind::of("text/plain").is_none());
        assert!(ParsedKind::of("application/xml").is_none());
    }
}
