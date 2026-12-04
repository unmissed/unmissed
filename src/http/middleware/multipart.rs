use laravel::http::header::{self, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};

/// The `Content-Type` a multipart webhook arrived with, before [`keep_multipart_bytes`] hid it.
#[derive(Clone)]
pub struct MultipartContentType(pub HeaderValue);

/// Keeps a multipart webhook's body exactly as sent. Laravel would otherwise split the form and
/// save its files to disk, losing the bytes the sender signed and the destination expects.
#[middleware]
pub async fn keep_multipart_bytes(request: Request, next: Next) -> laravel::Result<Response> {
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
