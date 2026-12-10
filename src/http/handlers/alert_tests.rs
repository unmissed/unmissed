use laravel::inertia;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::alerts::{self, AlertMessage};
use crate::actions::audit::{self, Entry};
use crate::actions::mailer;
use crate::http::handlers::alerts::{AlertForm, index};
use crate::models::{AlertKind, AuditAction};

/// Sends a test to what's in the add or edit form, before it's saved, so a URL can be checked
/// first.
pub async fn store(me: Actor, Valid(form): Valid<AlertForm>) -> laravel::Result<Redirect> {
    let form = form.checked().await?;

    let entry = Entry::new(AuditAction::AlertTested)
        .named(form.name())
        .details(json!({ "kind": form.kind, "to": alerts::shown_target(form.kind, &form.target) }));
    audit::record(Some(&me), entry).await?;

    let message = AlertMessage {
        event: "test",
        subject: "Unmissed alerts work".to_owned(),
        body: "This is a test. You'll get a message like this when one of your apps stops accepting webhooks, and another when it's back.".to_owned(),
        // A link like a real alert's, so the test posts the same shape it will.
        url: route!(index).ok(),
    };

    let sent = alerts::send_to_target(form.kind, &form.target, &message).await;
    let toast = match sent {
        // Safe to keep in the session: the error names only the alert URL's host...
        Err(error) => format!("The test didn't go through: {error}"),
        Ok(()) if form.kind == AlertKind::Email && !mailer::delivers() => {
            "This server can't send email yet, so the test went to its log.".to_owned()
        }
        Ok(()) => "Test sent.".to_owned(),
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(index))
}
