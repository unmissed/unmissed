use laravel::http::header::{self, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};

/// Pages never tell another site where the browser came from, so a link followed from a page
/// whose address holds a secret, like an invite, can't hand that secret on. Our own pages still
/// get it, which is how a form with an error goes back to itself.
#[middleware]
pub async fn same_origin_referrer(request: Request, next: Next) -> laravel::Result<Response> {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));

    Ok(response)
}
