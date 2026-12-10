use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::connections::{self, ConnectionInput};
use crate::models::{Destination, Source};

/// Sends this source's webhooks to a destination another source already uses, sharing its address,
/// rate limit and alerts.
pub async fn store(me: Actor, source: Source, Valid(form): Valid<ConnectionInput>) -> laravel::Result<Redirect> {
    let connection = connections::connect(&me, &source, form).await?;
    let refused = Destination::find(connection.destination_id)
        .await?
        .is_some_and(|destination| destination.refuses_from(&source));
    let toast = if refused {
        "Destination connected, but this source doesn't check signatures yet, so nothing goes there. Add its signing secret in Settings, or allow unchecked webhooks on the destination."
    } else if source.connected().await?.len() == 1 {
        "Destination connected. New webhooks go there."
    } else {
        "Destination connected. New webhooks go there too."
    };
    inertia::flash("toast", toast)?;

    Ok(Redirect::back())
}
