use laravel::inertia;
use laravel::prelude::*;

use crate::actions;
use crate::http::handlers::webhooks;
use crate::models::{Source, Webhook};

#[laravel::input]
#[validate(authenticated)]
pub struct ResendForm {
    pub destination_id: Option<i64>,
}

pub async fn store(webhook: Webhook, Valid(form): Valid<ResendForm>) -> laravel::Result<Redirect> {
    let source = Source::find_or_fail(webhook.source_id).await?;
    let all = source.destinations().await?;

    let destinations = match form.destination_id {
        Some(id) => all.into_iter().filter(|destination| destination.id == id).collect(),
        None => {
            let targets = actions::webhooks::resend_targets(&webhook, all.clone()).await?;

            // "Send anyway" on a webhook no filter matches is a deliberate choice to send it everywhere...
            if targets.is_empty() { all } else { targets }
        }
    };

    if destinations.is_empty() {
        laravel::abort!(404);
    }

    if !actions::webhooks::resend(&webhook, &destinations).await? {
        laravel::abort!(404);
    }

    inertia::flash("toast", "Sending it again now.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
