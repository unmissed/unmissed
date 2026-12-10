use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::webhooks;
use crate::models::{Delivery, Source};

/// Sends a test webhook Unmissed makes itself through the source, to every destination it goes to.
pub async fn store(me: Actor, source: Source) -> laravel::Result<Redirect> {
    let webhook = webhooks::send_test(&me, &source).await?;

    let sent = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .exists()
        .await?;
    let toast = if sent {
        "Test webhook sent. It shows up below."
    } else {
        "Test webhook received. Add a destination to send it on."
    };
    inertia::flash("toast", toast)?;

    Ok(Redirect::back())
}
