use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Destination, Id, Prefixed, Source, Webhook};

/// Sent by the CLI releases that read prefixed IDs. Older ones expect numbers and would fail on
/// every answer.
pub const PREFIXED_IDS_HEADER: &str = "unmissed-ids";

/// Tells a CLI too old for prefixed IDs to update, before anything else, so it hears that rather
/// than an error it can't read.
#[middleware]
pub async fn prefixed_ids(request: Request, next: Next) -> laravel::Result<Response> {
    let cli = request
        .header("user-agent")
        .is_some_and(|agent| agent.starts_with("unmissed-cli/"));
    if cli && request.header(PREFIXED_IDS_HEADER) != Some("prefixed") {
        return Ok(refuse(
            StatusCode::UPGRADE_REQUIRED,
            "Update the Unmissed CLI to use this server: run brew upgrade unmissed, or get the latest release at https://github.com/unmissed/cli/releases.",
        ));
    }

    Ok(next.run(request).await)
}

/// Says what's wrong with an ID in the path that's malformed or of another kind, where a bare 404
/// wouldn't.
#[middleware]
pub async fn path_ids(request: Request, next: Next) -> laravel::Result<Response> {
    let wrong = [
        ("source", wrong_kind::<Source> as fn(&str) -> Option<String>),
        ("destination", wrong_kind::<Destination>),
        ("webhook", wrong_kind::<Webhook>),
    ]
    .into_iter()
    .find_map(|(name, check)| request.route(name).and_then(check));
    if let Some(message) = wrong {
        return Ok(refuse(StatusCode::NOT_FOUND, &message));
    }

    Ok(next.run(request).await)
}

fn wrong_kind<M: Prefixed>(text: &str) -> Option<String> {
    text.parse::<Id<M>>().err().map(|error| error.to_string())
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "message": message }))).into_response()
}
