use laravel::http::HeaderMap;
use laravel::http::header::{self, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

/// The `Content-Type` a multipart webhook arrived with, before [`keep_multipart_bytes`] hid it.
#[derive(Clone)]
pub struct MultipartContentType(pub HeaderValue);

/// Keeps a multipart webhook's body exactly as sent. Laravel would otherwise split the form and
/// save its files to disk, losing the bytes the sender signed and the destination expects.
///
/// Conflicting `Content-Type` headers are refused: Laravel, the signature check and the
/// destination could each read the body as a different type.
#[middleware]
pub async fn keep_multipart_bytes(request: Request, next: Next) -> laravel::Result<Response> {
    if conflicting_content_types(request.headers()) {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Send a single Content-Type header." })),
        )
            .into_response());
    }

    let is_multipart = request
        .header(header::CONTENT_TYPE)
        .and_then(|value| value.split(';').next())
        .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("multipart/form-data"));
    if !is_multipart {
        return Ok(next.run(request).await);
    }

    let mut request = request.into_http();
    let original = request.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Some(original) = original {
        request.extensions_mut().insert(MultipartContentType(original));
    }

    Ok(next.run(Request::from_http(request)).await)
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
}
