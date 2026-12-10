use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::connections;
use crate::actions::destinations::{self, DestinationInput};
use crate::actions::resends;
use crate::http::handlers::sources;
use crate::models::{Destination, Role, Source, TeamPolicy};

/// The source's Destinations tab: where its webhooks go, and the form to add another.
pub async fn index(me: Actor, source: Source) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::view, ()).await?;

    let receiving_url = crate::actions::sources::receiving_url(&me, &source)?;
    let destinations = sources::connected_destinations(&me, &source).await?;
    // Only admins can connect one, so only they need the choices.
    let others = if me.role() == Role::Admin {
        sources::destination_choices(&source).await?
    } else {
        Vec::new()
    };
    let backlog = resends::backlog_count(&me, &source).await?;
    let signatures_checked = source.checks_signatures();

    Ok(inertia::render(
        "Sources/Destinations/Index",
        props! { source, receiving_url, destinations, others, backlog, signatures_checked },
    ))
}

/// Adds a destination from the source's page or its Destinations tab, and goes back there.
pub async fn store(me: Actor, source: Source, Valid(form): Valid<DestinationInput>) -> laravel::Result<Redirect> {
    let destination = destinations::create(&me, form, Some(&source)).await?;
    let toast = if destination.refuses_from(&source) {
        "Destination added, but this source doesn't check signatures yet, so nothing goes there. Add its signing secret in Settings, or allow unchecked webhooks on the destination."
    } else if destination.signing {
        "Destination added. New webhooks go there, signed by Unmissed. Copy the secret from the destination's page."
    } else if source.connected().await?.len() == 1 {
        "Destination added. New webhooks go there."
    } else {
        "Destination added. New webhooks go there too."
    };
    inertia::flash("toast", toast)?;

    Ok(Redirect::back())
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

    Ok(redirect!(index, &source))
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

    Ok(redirect!(index, &source))
}
