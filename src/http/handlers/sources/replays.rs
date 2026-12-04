use laravel::inertia;
use laravel::prelude::*;

use super::{EventFilters, events, show};
use crate::actions;
use crate::models::{Source, Webhook};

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

pub async fn store(source: Source, Query(filters): Query<EventFilters>) -> laravel::Result<Redirect> {
    if !filters.any() {
        laravel::abort!(422);
    }

    let destinations = source.destinations().await?;
    let mut resent = 0;

    // Rejected and duplicate webhooks only go out in bulk when that status is picked on purpose...
    for event in events(source.id, &filters, i64::MAX, MAX_REPLAY, true).await? {
        // Cleanup may have deleted it since the list was read...
        let Some(webhook) = Webhook::find(event.id).await? else {
            continue;
        };
        let targets = actions::webhooks::resend_targets(&webhook, destinations.clone()).await?;

        if !targets.is_empty() {
            actions::webhooks::resend(&webhook, &targets).await?;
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
