use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;

use super::{EventFilters, EventStatus, events, show};
use crate::actions;
use crate::models::{Role, Source, TeamPolicy, User, Webhook};

/// The most webhooks one bulk resend sends, so a broad filter can't flood a destination by accident...
pub const MAX_REPLAY: i64 = 1000;

pub async fn matching(source_id: i64, filters: &EventFilters) -> laravel::Result<Option<usize>> {
    if !filters.any() {
        return Ok(None);
    }

    Ok(Some(
        events(source_id, filters, i64::MAX, MAX_REPLAY + 1, true).await?.len(),
    ))
}

pub async fn store(
    Authenticated(me): Authenticated<User>,
    source: Source,
    Query(filters): Query<EventFilters>,
) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::resend, ()).await?;
    if !filters.any() {
        laravel::abort!(422, "Choose a filter before resending webhooks.");
    }
    // Only admins forward webhooks that failed their signature check, as with a single resend.
    if filters.status == Some(EventStatus::Rejected) {
        me.authorize(TeamPolicy::manage, ()).await?;
    }
    let admin = me.role == Role::Admin;

    let connections = source.connections().await?;
    let mut resent = 0;

    // Rejected and duplicate webhooks only go out in bulk when that status is picked on purpose...
    // The cap keeps the newest, but they're queued oldest first so apps see them roughly in order.
    for event in events(source.id, &filters, i64::MAX, MAX_REPLAY, true)
        .await?
        .into_iter()
        .rev()
    {
        // Cleanup may have deleted it since the list was read...
        let Some(webhook) = Webhook::find(event.id).await? else {
            continue;
        };
        // An admin may have forwarded a rejected one already, so it can show up as failed too.
        if webhook.rejection.is_some() && !admin {
            continue;
        }
        let targets = actions::webhooks::resend_targets(&webhook, &connections).await?;

        if !targets.is_empty() && actions::webhooks::resend(&webhook, &targets).await? {
            resent += 1;
        }
    }

    let toast = match resent {
        0 => "Nothing to resend: none of these match a destination.".to_owned(),
        1 => "Sending 1 webhook again now.".to_owned(),
        count => format!("Sending {count} webhooks again now."),
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(show, &source).with_query(&filters))
}
