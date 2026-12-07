use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::connections::{self, ConnectionInput};
use crate::models::Source;

/// Sends this source's webhooks to a destination another source already uses, sharing its address,
/// rate limit and alerts.
pub async fn store(me: Actor, source: Source, Valid(form): Valid<ConnectionInput>) -> laravel::Result<Redirect> {
    connections::connect(&me, &source, form).await?;
    let toast = match source.connected().await?.len() {
        1 => "Destination connected. New webhooks go there.",
        _ => "Destination connected. New webhooks go there too.",
    };
    inertia::flash("toast", toast)?;

    Ok(Redirect::back())
}
