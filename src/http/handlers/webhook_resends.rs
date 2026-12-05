use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;

use crate::actions;
use crate::http::handlers::webhooks;
use crate::models::{Source, TeamPolicy, User, Webhook};

#[laravel::input]
#[validate(authenticated)]
pub struct ResendForm {
    pub destination_id: Option<i64>,
}

pub async fn store(
    Authenticated(me): Authenticated<User>,
    webhook: Webhook,
    Valid(form): Valid<ResendForm>,
) -> laravel::Result<Redirect> {
    // Forwarding a webhook that failed its signature check overrides the source's settings, and
    // anyone who can see the receiving URL could have sent it.
    if webhook.rejection.is_some() {
        me.authorize(TeamPolicy::manage, ()).await?;
    }

    let source = Source::find_or_fail(webhook.source_id).await?;
    let connections = source.connections().await?;
    let all: Vec<i64> = connections.iter().map(|connection| connection.destination_id).collect();

    let destinations: Vec<i64> = match form.destination_id {
        Some(id) => all.into_iter().filter(|&destination_id| destination_id == id).collect(),
        None => {
            let targets = actions::webhooks::resend_targets(&webhook, &connections).await?;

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

    inertia::flash("toast", "Resend queued.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
