use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::connections;
use crate::actions::destinations::{self, DestinationInput};
use crate::http::handlers::sources;
use crate::models::{Destination, Source};

pub async fn store(me: Actor, source: Source, Valid(form): Valid<DestinationInput>) -> laravel::Result<Redirect> {
    destinations::create(&me, form, Some(&source)).await?;
    inertia::flash("toast", "Destination added. New webhooks go here too.")?;

    Ok(redirect!(sources::edit, &source))
}

/// Saves the destination's own settings, which apply to every source sending there, and this
/// source's filter.
pub async fn update(
    me: Actor,
    source: Source,
    destination: Destination,
    Valid(form): Valid<DestinationInput>,
) -> laravel::Result<Redirect> {
    let updated = destinations::update(&me, &destination, form, Some(&source)).await?;

    let toast = match updated.released {
        0 => "Destination saved.".to_owned(),
        1 => "Destination saved. 1 held webhook is being sent to the new address now.".to_owned(),
        n => format!("Destination saved. {n} held webhooks are being sent to the new address now."),
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(sources::edit, &source))
}

/// Stops this source's webhooks going to the destination. The destination stays, with its history.
pub async fn destroy(me: Actor, source: Source, destination: Destination) -> laravel::Result<Redirect> {
    connections::disconnect(&me, &source, &destination).await?;
    inertia::flash(
        "toast",
        format!(
            "Destination disconnected. Webhooks from {} stop going there.",
            source.name
        ),
    )?;

    Ok(redirect!(sources::edit, &source))
}
