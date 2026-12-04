use laravel::prelude::*;

use crate::actions;
use crate::actions::signatures;
use crate::models::Source;

pub async fn store(source: Source, request: Request) -> laravel::Result<Response> {
    let Some(body) = request.content() else {
        return Ok((
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Multipart bodies are not supported yet.",
        )
            .into_response());
    };

    let headers = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect::<Vec<_>>();

    if let Some(challenge) = signatures::slack_challenge(&source, &headers, body) {
        return Ok(Json(serde_json::json!({ "challenge": challenge })).into_response());
    }

    let method = request.method().as_str().to_owned();

    let webhook = actions::webhooks::receive(&source, &method, headers, body.to_vec()).await?;

    if let Some(rejection) = webhook.rejection {
        return Ok((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": rejection })),
        )
            .into_response());
    }

    if webhook.duplicate_of.is_some() {
        return Ok(Json(serde_json::json!({ "received": true, "duplicate": true })).into_response());
    }

    Ok(Json(serde_json::json!({ "received": true })).into_response())
}
