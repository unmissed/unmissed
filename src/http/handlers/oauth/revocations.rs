use laravel::http::header::{self, HeaderValue};
use laravel::prelude::*;

use crate::actions::oauth::tokens::{self, TokenError};

/// A revocation request (RFC 7009). Apps are public clients, so it names the app rather than
/// proving it.
#[laravel::input]
pub struct RevocationParams {
    pub token: Option<String>,
    pub token_type_hint: Option<String>,
    pub client_id: Option<String>,
}

/// The revocation endpoint: an app signing out disconnects itself. Answers `200` whether or not
/// the token still worked, as RFC 7009 asks.
pub async fn store(request: Request) -> laravel::Result<Response> {
    let params = request.parse::<RevocationParams>().ok();
    let mut response = match params
        .as_ref()
        .and_then(|params| params.token.as_deref().zip(params.client_id.as_deref()))
    {
        Some((token, client_id)) => {
            tokens::revoke(token, client_id).await?;
            StatusCode::OK.into_response()
        }
        None => (
            StatusCode::BAD_REQUEST,
            Json(TokenError {
                error: "invalid_request",
                error_description: "Send token and client_id as a form.".to_owned(),
            }),
        )
            .into_response(),
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));

    Ok(response)
}
