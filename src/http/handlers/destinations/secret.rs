use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::destinations;
use crate::models::Destination;

/// Gives the destination a new signing secret. The old one keeps signing alongside it for a day.
pub async fn store(me: Actor, destination: Destination) -> laravel::Result<Redirect> {
    destinations::rotate_secret(&me, &destination).await?;
    inertia::flash(
        "toast",
        "New signing secret made. The old one keeps working for 24 hours, so update your app before then.",
    )?;

    Ok(Redirect::back())
}
