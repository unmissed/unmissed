use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

pub mod pings;

use serde_json::json;

use crate::actions;
use crate::actions::audit::{self, Entry};
use crate::models::{Alert, AlertKind, AuditAction, TeamPolicy, User};

#[laravel::input(fills = Alert)]
#[validate(authorize(TeamPolicy::manage))]
pub struct AlertForm {
    #[validate(invalid = "Choose email or webhook.")]
    pub kind: AlertKind,
    #[validate(
        required.message("Enter an email address or URL."),
        max_length(2048).message("Keep this under :max characters.")
    )]
    pub target: String,
}

impl AlertForm {
    fn checked(mut self) -> laravel::Result<Self> {
        self.target = self.target.trim().to_owned();

        let valid = match self.kind {
            AlertKind::Email => self.target.contains('@') && !self.target.contains(char::is_whitespace),
            AlertKind::Webhook => self.target.starts_with("https://") || self.target.starts_with("http://"),
        };

        if !valid {
            match self.kind {
                AlertKind::Email => invalid!(target => "Enter an email address, like you@example.com."),
                AlertKind::Webhook => invalid!(target => "Enter a URL starting with https://."),
            }
        }

        Ok(self)
    }
}

/// Admins only, since a webhook alert's URL can be a secret.
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let alerts = Alert::query().order_by(Alert::id).get().await?;
    let outages = actions::alerts::outages().await?;
    let email_ready = actions::mailer::delivers();

    Ok(inertia::render("Alerts/Index", props! { alerts, outages, email_ready }))
}

pub async fn store(Authenticated(me): Authenticated<User>, Valid(form): Valid<AlertForm>) -> laravel::Result<Redirect> {
    let form = form.checked()?;

    let alert = db::transaction(async |_| {
        let alert = create!(Alert { ..&form }).await?;
        audit::record(Some(&me), alert_entry(AuditAction::AlertAdded, &alert)).await?;

        Ok(alert)
    })
    .await?;
    let caught_up = actions::alerts::catch_up(&alert).await;

    let toast = match (caught_up.down, caught_up.reached.as_slice()) {
        (0, _) => "Alert added. Send a test to check it arrives.".to_owned(),
        (_, []) => "Alert added, but it couldn't be reached. Send a test to check it.".to_owned(),
        (_, [host]) => format!("Alert added. {host} is down right now, so we just sent it."),
        (_, hosts) => format!(
            "Alert added. {} apps are down right now, so we just sent those alerts.",
            hosts.len()
        ),
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(index))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, alert: Alert) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    db::transaction(async |_| {
        audit::record(Some(&me), alert_entry(AuditAction::AlertRemoved, &alert)).await?;

        alert.delete().await
    })
    .await?;

    inertia::flash("toast", "Alert removed.")?;

    Ok(redirect!(index))
}

/// A webhook alert's URL is often a secret, like a Slack incoming webhook, so the log keeps only
/// where it goes.
fn alert_entry(action: AuditAction, alert: &Alert) -> Entry {
    let target = match alert.kind {
        AlertKind::Email => alert.target.clone(),
        AlertKind::Webhook => actions::links::masked(&alert.target),
    };

    Entry::new(action)
        .on(alert.id, target)
        .details(json!({ "kind": alert.kind }))
}
