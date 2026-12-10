use laravel::db;
use laravel::inertia;
use laravel::prelude::*;

use crate::actions;
use crate::actions::actor::Actor;
use crate::actions::audit;
use crate::http::handlers::alerts::{alert_entry, caught_up_toast, index};
use crate::models::{Alert, AlertId, AuditAction, TeamPolicy};

/// Pausing stops every message to this alert, including the catch-up for apps already down.
pub async fn store(me: Actor, alert: Alert) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    switch(&me, alert, false).await?;
    inertia::flash("toast", "Alert paused. It gets nothing until you turn it back on.")?;

    Ok(redirect!(index))
}

/// Turned back on, it missed what happened while it was paused, so it's caught up like a new
/// alert.
pub async fn destroy(me: Actor, alert: Alert) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let toast = match switch(&me, alert, true).await? {
        Some(alert) => caught_up_toast("Alert is on", &actions::alerts::catch_up(&alert).await),
        None => "Alert is on.".to_owned(),
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(index))
}

/// Turns the alert on or off, returning it only when this request changed it, so two clicks at
/// once log and catch up once.
async fn switch(me: &Actor, alert: Alert, enabled: bool) -> laravel::Result<Option<Alert>> {
    let action = if enabled {
        AuditAction::AlertResumed
    } else {
        AuditAction::AlertPaused
    };

    db::transaction(async |_| {
        let now = laravel::now().timestamp();
        let changed = db::query!(
            "UPDATE alerts SET enabled = {enabled}, updated_at = {now}
             WHERE id = {alert.id} AND enabled <> {enabled} RETURNING id"
        )
        .update_returning_all_as::<AlertId>()
        .await?;
        if changed.is_empty() {
            return Ok(None);
        }

        let alert = Alert { enabled, ..alert };
        audit::record(Some(me), alert_entry(action, &alert)).await?;

        Ok(Some(alert))
    })
    .await
}
