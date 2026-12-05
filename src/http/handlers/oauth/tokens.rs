use laravel::http::header::{self, HeaderValue};
use laravel::prelude::*;

use crate::actions::oauth::tokens::{self, TokenError, TokenParams};

/// The token endpoint. Apps are public clients, proven by PKCE, so it takes no client secret.
pub async fn store(request: Request) -> laravel::Result<Response> {
    let issued = match request.parse::<TokenParams>() {
        Ok(params) => tokens::issue(&params).await?,
        Err(_) => Err(TokenError {
            error: "invalid_request",
            error_description: "Send the parameters as a form.".to_owned(),
        }),
    };

    let mut response = match issued {
        Ok(tokens) => Json(tokens).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(error)).into_response(),
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));

    Ok(response)
}
