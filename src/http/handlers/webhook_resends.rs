use laravel::inertia;
use laravel::prelude::*;

use crate::actions;
use crate::http::handlers::webhooks;
use crate::models::Webhook;

pub async fn store(webhook: Webhook) -> laravel::Result<Redirect> {
    actions::webhooks::resend(&webhook).await?;

    inertia::flash("toast", "Sending it again now.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
