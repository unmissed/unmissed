use laravel::inertia;
use laravel::prelude::*;

use crate::actions;
use crate::http::handlers::webhooks;
use crate::models::{Delivery, Destination, Source, Webhook};

#[laravel::input]
#[validate(authenticated)]
pub struct ResendForm {
    pub destination_id: Option<i64>,
}

pub async fn store(webhook: Webhook, Valid(form): Valid<ResendForm>) -> laravel::Result<Redirect> {
    let source = Source::find_or_fail(webhook.source_id).await?;
    let mut destinations: Vec<Destination> = source
        .destinations()
        .await?
        .into_iter()
        .filter(|destination| form.destination_id.is_none_or(|id| id == destination.id))
        .collect();

    // Resending to all keeps to the destinations it already went to, so filters still apply...
    if form.destination_id.is_none() {
        let sent_to: Vec<i64> = Delivery::query()
            .filter(Delivery::webhook_id.eq(webhook.id))
            .get()
            .await?
            .iter()
            .map(|delivery| delivery.destination_id)
            .collect();

        if !sent_to.is_empty() {
            destinations.retain(|destination| sent_to.contains(&destination.id));
        }
    }

    if destinations.is_empty() {
        laravel::abort!(404);
    }

    actions::webhooks::resend(&webhook, &destinations).await?;

    inertia::flash("toast", "Sending it again now.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
