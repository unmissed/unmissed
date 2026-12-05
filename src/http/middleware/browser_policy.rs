use laravel::http::header::{self, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};

/// Pages never tell another site where the browser came from, so a link followed from a page
/// whose address holds a secret, like an invite, can't hand that secret on. Our own pages still
/// get it, which is how a form with an error goes back to itself.
///
/// No other site can show our pages in a frame either, where it could trick someone into clicking
/// Allow on the consent screen.
#[middleware]
pub async fn page_headers(request: Request, next: Next) -> laravel::Result<Response> {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("frame-ancestors 'none'"),
    );

    Ok(response)
}
