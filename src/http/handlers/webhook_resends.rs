use laravel::inertia;
use laravel::prelude::*;

use crate::actions;
use crate::http::handlers::webhooks;
use crate::models::{Destination, Source, Webhook};

#[laravel::input]
#[validate(authenticated)]
pub struct ResendForm {
    pub destination_id: Option<i64>,
}

pub async fn store(webhook: Webhook, Valid(form): Valid<ResendForm>) -> laravel::Result<Redirect> {
    let source = Source::find_or_fail(webhook.source_id).await?;
    let destinations: Vec<Destination> = source
        .destinations()
        .await?
        .into_iter()
        .filter(|destination| form.destination_id.is_none_or(|id| id == destination.id))
        .collect();

    if destinations.is_empty() {
        laravel::abort!(404);
    }

    actions::webhooks::resend(&webhook, &destinations).await?;

    inertia::flash("toast", "Sending it again now.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
