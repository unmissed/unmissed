use laravel::db;
use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;

use crate::actions;
use crate::actions::actor::Actor;
use crate::actions::audit;
use crate::http::handlers::alerts::{alert_entry, caught_up_toast, index};
use crate::models::{Alert, AuditAction, TeamPolicy};

/// Pausing stops every message to this alert, including the catch-up for apps already down.
pub async fn store(me: Actor, alert: Alert) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    if alert.enabled {
        switch(&me, alert, false).await?;
    }
    inertia::flash("toast", "Alert paused. It gets nothing until you turn it back on.")?;

    Ok(redirect!(index))
}

/// Turned back on, it missed what happened while it was paused, so it's caught up like a new
/// alert.
pub async fn destroy(me: Actor, alert: Alert) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let toast = if alert.enabled {
        "Alert is on.".to_owned()
    } else {
        let alert = switch(&me, alert, true).await?;
        caught_up_toast("Alert is on", &actions::alerts::catch_up(&alert).await)
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(index))
}

async fn switch(me: &Actor, alert: Alert, enabled: bool) -> laravel::Result<Alert> {
    let action = if enabled {
        AuditAction::AlertResumed
    } else {
        AuditAction::AlertPaused
    };

    db::transaction(async |_| {
        let mut alert = alert;
        update!(alert { enabled: enabled }).await?;
        audit::record(Some(me), alert_entry(action, &alert)).await?;

        Ok(alert)
    })
    .await
}
