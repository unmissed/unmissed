use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::resends;
use crate::models::Source;

/// Sends the webhooks that arrived before the source had a destination, and goes back.
pub async fn store(me: Actor, source: Source) -> laravel::Result<Redirect> {
    let resent = match resends::backlog(&source).await? {
        Some(filters) => resends::bulk(&me, &filters, None, false).await?.resent,
        None => 0,
    };

    let toast = match resent {
        0 => "Nothing to resend.".to_owned(),
        1 => "Sending 1 webhook now.".to_owned(),
        count => format!("Sending {count} webhooks now."),
    };
    inertia::flash("toast", toast)?;

    Ok(Redirect::back())
}
