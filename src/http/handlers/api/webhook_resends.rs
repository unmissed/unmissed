use laravel::prelude::*;
use serde::Serialize;

use super::webhooks::whole_number;
use crate::actions::actor::Actor;
use crate::actions::resends;
use crate::models::Webhook;

#[laravel::query]
pub struct ResendQuery {
    /// Only this destination, by id. Without it, the destinations that didn't get it, or all of them
    /// again when every one did.
    pub destination: Option<String>,
}

#[derive(Serialize)]
pub struct Resent {
    pub destination_ids: Vec<i64>,
    pub message: &'static str,
}

pub async fn store(
    me: Actor,
    webhook: Webhook,
    Query(query): Query<ResendQuery>,
) -> laravel::Result<(StatusCode, Json<Resent>)> {
    let destination = whole_number(query.destination.as_deref(), "destination", 1)?;

    let Some(destination_ids) = resends::one(&me, &webhook, destination).await? else {
        laravel::abort!(
            422,
            "Nothing to resend: no destination this source sends to takes this webhook. Check the source's destinations and their filters."
        );
    };

    Ok((
        StatusCode::ACCEPTED,
        Json(Resent {
            destination_ids,
            message: "Resend queued.",
        }),
    ))
}
