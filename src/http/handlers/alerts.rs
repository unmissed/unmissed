use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidationError, invalid};
use serde::Serialize;

pub mod pause;

use serde_json::json;

use crate::actions;
use crate::actions::actor::Actor;
use crate::actions::alerts::CatchUp;
use crate::actions::audit::{self, Entry};
use crate::models::{Alert, AlertId, AlertKind, AuditAction, TeamPolicy};

#[laravel::input(fills = Alert)]
#[validate(authorize(TeamPolicy::manage))]
pub struct AlertForm {
    #[fill(skip)]
    #[validate(max_length(80).message("Keep the name under :max characters."))]
    pub name: Option<String>,
    #[validate(invalid = "Choose email, Slack, Discord or webhook.")]
    pub kind: AlertKind,
    #[validate(
        required.message("Enter an email address or URL."),
        max_length(2048).message("Keep this under :max characters.")
    )]
    pub target: String,
}

impl AlertForm {
    /// Trims what was typed, names an unnamed alert after its type, and checks the target fits
    /// the type, so a Slack URL can't be saved as a Discord alert.
    pub async fn checked(mut self) -> laravel::Result<Self> {
        let name = self.name.as_deref().map(str::trim).unwrap_or_default();
        self.name = Some(match name {
            "" => self.kind.label().to_owned(),
            name => name.to_owned(),
        });
        self.target = self.target.trim().to_owned();

        let problem = match self.kind {
            AlertKind::Email if is_email(&self.target).await? => None,
            AlertKind::Email => Some("Enter an email address, like you@example.com.".to_owned()),
            kind => url_problem(kind, &self.target),
        };
        if let Some(problem) = problem {
            invalid!(target => problem);
        }

        Ok(self)
    }

    /// The name to save, once [`checked`](Self::checked) has filled in a default.
    pub fn name(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.kind.label().to_owned())
    }
}

const SLACK_EXAMPLE: &str = "https://hooks.slack.com/services/…";
const DISCORD_EXAMPLE: &str = "https://discord.com/api/webhooks/…";

/// The same check as the email on the forgot password form, so a list of addresses or a
/// half-typed one isn't saved.
async fn is_email(target: &str) -> laravel::Result<bool> {
    let input = serde_json::Map::from_iter([("target".to_owned(), json!(target))]);

    match Rules::new().field("target", [Rule::email()]).validate(&input).await {
        Ok(()) => Ok(true),
        Err(ValidationError::Invalid(_)) => Ok(false),
        Err(ValidationError::Failed(error)) => Err(error),
    }
}

fn url_problem(kind: AlertKind, target: &str) -> Option<String> {
    let slack = is_slack(target);
    let discord = is_discord(target);

    match kind {
        AlertKind::Email => None,
        AlertKind::Slack if slack => None,
        AlertKind::Slack if discord => Some(format!(
            "That's a Discord URL. Choose Discord, or paste a Slack incoming webhook URL, like {SLACK_EXAMPLE}"
        )),
        AlertKind::Slack => Some(format!("Paste a Slack incoming webhook URL, like {SLACK_EXAMPLE}")),
        AlertKind::Discord if discord => None,
        AlertKind::Discord if slack => Some(format!(
            "That's a Slack URL. Choose Slack, or paste a Discord webhook URL, like {DISCORD_EXAMPLE}"
        )),
        AlertKind::Discord => Some(format!("Paste a Discord webhook URL, like {DISCORD_EXAMPLE}")),
        AlertKind::Webhook if is_web_url(target) => None,
        AlertKind::Webhook => Some("Enter a full URL, like https://your-app.com/alerts.".to_owned()),
    }
}

fn is_web_url(target: &str) -> bool {
    url::Url::parse(target).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| !host.is_empty())
    })
}

fn is_slack(target: &str) -> bool {
    url::Url::parse(target).is_ok_and(|url| {
        url.scheme() == "https" && url.host_str() == Some("hooks.slack.com") && url.path().starts_with("/services/")
    })
}

/// The hosts and paths Discord gives webhook URLs, with or without an API version like
/// `/api/v10/webhooks/`. The migration moves the same URLs to Discord.
fn is_discord(target: &str) -> bool {
    url::Url::parse(target).is_ok_and(|url| {
        let Some(path) = url.path().strip_prefix("/api/") else {
            return false;
        };
        let path = match path.split_once('/') {
            Some((version, rest))
                if version.len() > 1
                    && version.starts_with('v')
                    && version[1..].bytes().all(|b| b.is_ascii_digit()) =>
            {
                rest
            }
            _ => path,
        };

        url.scheme() == "https"
            && matches!(
                url.host_str(),
                Some("discord.com" | "ptb.discord.com" | "canary.discord.com" | "discordapp.com")
            )
            && path.starts_with("webhooks/")
    })
}

/// An alert as the list shows it. The page is for admins only, who may see the full target to
/// edit it; the row itself shows only `to`.
#[derive(Serialize)]
struct AlertRow {
    id: AlertId,
    name: String,
    kind: AlertKind,
    target: String,
    to: String,
    enabled: bool,
}

/// Admins only, since a webhook alert's URL can be a secret.
pub async fn index(me: Actor) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let alerts: Vec<AlertRow> = Alert::query()
        .order_by(Alert::id)
        .get()
        .await?
        .into_iter()
        .map(|alert| AlertRow {
            to: actions::alerts::shown_target(alert.kind, &alert.target),
            id: alert.id,
            name: alert.name,
            kind: alert.kind,
            target: alert.target,
            enabled: alert.enabled,
        })
        .collect();
    let outages = actions::alerts::outages().await?;
    let email_ready = actions::mailer::delivers();

    Ok(inertia::render("Alerts/Index", props! { alerts, outages, email_ready }))
}

pub async fn store(me: Actor, Valid(form): Valid<AlertForm>) -> laravel::Result<Redirect> {
    let form = form.checked().await?;

    let alert = db::transaction(async |_| {
        let alert = create!(Alert {
            name: form.name(),
            ..&form
        })
        .await?;
        audit::record(Some(&me), alert_entry(AuditAction::AlertAdded, &alert)).await?;

        Ok(alert)
    })
    .await?;
    let caught_up = actions::alerts::catch_up(&alert).await;

    inertia::flash("toast", caught_up_toast("Alert added", &caught_up))?;

    Ok(redirect!(index))
}

/// A new address hasn't heard about apps already down, so it's caught up like a new alert.
/// The row is locked and read again first, so a pause or edit that lands meanwhile is seen: a
/// paused alert isn't caught up, and the log compares with what was really saved.
pub async fn update(me: Actor, alert: Alert, Valid(form): Valid<AlertForm>) -> laravel::Result<Redirect> {
    let form = form.checked().await?;

    let (before, alert) = db::transaction(async |_| {
        let before = Alert::query()
            .filter(Alert::id.eq(alert.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let mut alert = before.clone();
        update!(alert {
            name: form.name(),
            ..&form
        })
        .await?;

        let changes = audit::alert_changes(&before, &alert);
        if !changes.is_empty() {
            let entry = alert_entry(AuditAction::AlertUpdated, &alert)
                .on(alert.id, before.name.clone())
                .changes(changes);
            audit::record(Some(&me), entry).await?;
        }

        Ok((before, alert))
    })
    .await?;

    // Only a new address missed the outages; a new type on the same one already heard of them.
    let toast = if alert.target != before.target && alert.enabled {
        caught_up_toast("Alert saved", &actions::alerts::catch_up(&alert).await)
    } else {
        "Alert saved.".to_owned()
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(index))
}

pub async fn destroy(me: Actor, alert: Alert) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    db::transaction(async |_| {
        audit::record(Some(&me), alert_entry(AuditAction::AlertRemoved, &alert)).await?;

        alert.delete().await
    })
    .await?;

    inertia::flash("toast", "Alert removed.")?;

    Ok(redirect!(index))
}

pub(crate) fn caught_up_toast(done: &str, caught_up: &CatchUp) -> String {
    match (caught_up.down, caught_up.reached.as_slice()) {
        (0, _) => format!("{done}. Send a test to check it arrives."),
        (_, []) => format!("{done}, but it couldn't be reached. Send a test to check it."),
        (_, [host]) => format!("{done}. {host} is down right now, so we just sent it."),
        (_, hosts) => format!(
            "{done}. {} apps are down right now, so we just sent an alert about them.",
            hosts.len()
        ),
    }
}

/// The log keeps the alert's name and where it goes, with only the host of a URL, since Slack
/// and Discord keep their secret in the path.
pub(crate) fn alert_entry(action: AuditAction, alert: &Alert) -> Entry {
    Entry::new(action)
        .on(alert.id, alert.name.clone())
        .details(json!({ "kind": alert.kind, "to": actions::alerts::shown_target(alert.kind, &alert.target) }))
}
