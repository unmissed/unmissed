use laravel::inertia;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::alerts::{self, AlertMessage};
use crate::actions::audit::{self, Entry};
use crate::http::handlers::alerts::{AlertForm, index};
use crate::models::AuditAction;

/// Sends a test to what's in the add or edit form, before it's saved, so a URL can be checked
/// first.
pub async fn store(me: Actor, Valid(form): Valid<AlertForm>) -> laravel::Result<Redirect> {
    let form = form.checked()?;

    let entry = Entry::new(AuditAction::AlertTested)
        .named(form.name())
        .details(json!({ "kind": form.kind, "to": alerts::shown_target(form.kind, &form.target) }));
    audit::record(Some(&me), entry).await?;

    let message = AlertMessage {
        event: "test",
        subject: "Unmissed alerts work".to_owned(),
        body: "This is a test. You'll get a message like this when one of your apps stops accepting webhooks, and another when it's back.".to_owned(),
        url: None,
    };

    match alerts::send_to_target(form.kind, &form.target, &message).await {
        Ok(()) => inertia::flash("toast", "Test sent.")?,
        Err(error) => inertia::flash("toast", format!("The test didn't go through: {error}"))?,
    }

    Ok(redirect!(index))
}
