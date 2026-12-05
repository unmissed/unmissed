use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia;
use laravel::prelude::*;
use serde_json::json;

use crate::actions;
use crate::actions::audit::{self, Entry};
use crate::http::handlers::webhooks;
use crate::models::{AuditAction, Delivery, Destination, Source, TeamPolicy, User, Webhook};

#[laravel::input]
#[validate(authorize(TeamPolicy::resend))]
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
            let never_sent = !Delivery::query()
                .filter(Delivery::webhook_id.eq(webhook.id))
                .exists()
                .await?;

            // "Send anyway" on a webhook no filter matches is a deliberate choice to send it everywhere...
            // One that went only to since-disconnected destinations isn't, so it stays away from filters that skipped it.
            if targets.is_empty() && never_sent { all } else { targets }
        }
    };

    if destinations.is_empty() {
        laravel::abort!(404);
    }

    let only = match form.destination_id {
        Some(id) => Destination::find(id).await?,
        None => None,
    };
    let resent = db::transaction(async |_| {
        if !actions::webhooks::resend(&webhook, &destinations).await? {
            return Ok(false);
        }

        let action = match webhook.rejection {
            Some(_) => AuditAction::RejectedWebhookForwarded,
            None => AuditAction::WebhookResent,
        };
        audit::record(
            Some(&me),
            Entry::new(action)
                .on(webhook.id, format!("#{}", webhook.id))
                .details(json!({
                    "source": source.name,
                    "destination": only.as_ref().map(|destination| audit::url(&destination.url)),
                    "destination_id": only.as_ref().map(|destination| destination.id),
                })),
        )
        .await?;

        Ok(true)
    })
    .await?;

    if !resent {
        laravel::abort!(404);
    }

    inertia::flash("toast", "Resend queued.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
