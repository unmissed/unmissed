use laravel::inertia;
use laravel::prelude::*;

use super::{EventFilters, show};
use crate::actions::actor::Actor;
use crate::actions::resends::{self, MAX_BULK};
use crate::actions::search::{self, Filters, Picking};
use crate::models::{Role, Source};

/// How many webhooks a bulk resend would check, up to one more than it sends, or `None` without a filter.
pub async fn matching(me: &Actor, filters: &Filters) -> laravel::Result<Option<usize>> {
    if !filters.any() {
        return Ok(None);
    }
    let picking = Picking::Resending {
        admin: me.role == Role::Admin,
    };

    Ok(Some(
        search::matching(filters, None, MAX_BULK + 1, picking).await?.len(),
    ))
}

pub async fn store(me: Actor, source: Source, Query(filters): Query<EventFilters>) -> laravel::Result<Redirect> {
    let resent = resends::bulk(&me, &filters.on(&source), None, false).await?;

    let toast = match resent.resent {
        0 => "Nothing to resend: none of these match a destination that takes them.".to_owned(),
        1 => "Sending 1 webhook again now.".to_owned(),
        count => format!("Sending {count} webhooks again now."),
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(show, &source).with_query(&filters))
}
