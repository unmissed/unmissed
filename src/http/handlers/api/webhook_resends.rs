use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::resends;
use crate::models::{DestinationId, Webhook};

#[laravel::query]
pub struct ResendQuery {
    /// Only this destination, by ID. Without it, the destinations that didn't get it, or all of them
    /// again when every one did.
    pub destination: Option<String>,
}

#[derive(Serialize)]
pub struct Resent {
    pub destination_ids: Vec<DestinationId>,
    pub message: &'static str,
}

pub async fn store(
    me: Actor,
    webhook: Webhook,
    Query(query): Query<ResendQuery>,
) -> laravel::Result<(StatusCode, Json<Resent>)> {
    let destination = match query.destination.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => match id.parse::<DestinationId>() {
            Ok(id) => Some(id),
            Err(error) => invalid!(destination => error.to_string()),
        },
        None => None,
    };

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
