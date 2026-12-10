use laravel::db;
use laravel::http::client;
use laravel::mail::{self, Mailable, Message};
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::{deliveries, mailer};
use crate::http::handlers::destinations;
use crate::models::{Alert, AlertKind, Delivery, Destination, DestinationId};

/// How many tries in a row must fail before an app counts as down, so one blip doesn't page anyone...
pub const DOWN_AFTER_ATTEMPTS: i32 = 3;

#[derive(Clone, Debug)]
pub struct AlertMessage {
    pub event: &'static str,
    pub subject: String,
    pub body: String,
    pub url: Option<String>,
}

impl Mailable for AlertMessage {
    fn build(&self) -> laravel::Result<Message> {
        let body = match &self.url {
            Some(url) => format!("{}\n\n{url}", self.body),
            None => self.body.clone(),
        };

        Ok(Message::new().subject(&self.subject).text(body))
    }
}

/// Alerts once when a destination keeps failing, then stays quiet until it recovers...
pub async fn failed(destination: &Destination, delivery: &Delivery, problem: &str) -> laravel::Result<()> {
    if delivery.attempts_count < DOWN_AFTER_ATTEMPTS {
        return Ok(());
    }

    // Anything delivered since this one arrived means the app is up and only this payload is refused...
    let now = laravel::now().timestamp();
    let opened = db::query!(
        "UPDATE destinations SET alerted_at = {now}
         WHERE id = {destination.id} AND url = {destination.url} AND alerted_at IS NULL
           AND (last_delivered_at IS NULL OR last_delivered_at <= {delivery.created_at})
         RETURNING id"
    )
    .update_returning_all_as::<DestinationId>()
    .await?;

    if opened.is_empty() {
        return Ok(());
    }

    let from = from_sources(destination).await?;
    let host = host(&destination.url);

    send(&AlertMessage {
        event: "destination.down",
        subject: format!("{host} isn't accepting webhooks"),
        body: format!(
            "{host} has failed {} times in a row ({problem}). Webhooks{from} are safe: Unmissed is holding them and will keep retrying. We'll tell you when it's back.",
            delivery.attempts_count
        ),
        url: route!(destinations::show, destination).ok(),
    })
    .await;

    Ok(())
}

pub async fn delivered(destination: &Destination) -> laravel::Result<()> {
    // One transaction, so a failed release leaves the app down and the next success tries again.
    // The alert goes after the commit, when "being delivered now" is true. A late success from an
    // address the app has since moved from says nothing about the new one, so it closes nothing.
    let recovered = db::transaction(async |_| {
        let now = laravel::now().timestamp();
        let closed = db::query!(
            "UPDATE destinations SET alerted_at = NULL, recovered_at = {now}
             WHERE id = {destination.id} AND url = {destination.url} AND alerted_at IS NOT NULL RETURNING id"
        )
        .update_returning_all_as::<DestinationId>()
        .await?;
        if !closed.is_empty() {
            deliveries::release_held(destination.id).await?;
        }

        Ok(!closed.is_empty())
    })
    .await?;

    if !recovered {
        return Ok(());
    }

    let from = from_sources(destination).await?;
    let host = host(&destination.url);

    send(&AlertMessage {
        event: "destination.recovered",
        subject: format!("{host} is back"),
        body: format!("{host} is accepting webhooks again. Anything held{from} is being delivered now."),
        url: route!(destinations::show, destination).ok(),
    })
    .await;

    Ok(())
}

/// An app that isn't accepting webhooks right now, shown by its host only...
#[derive(Clone, Debug, Serialize)]
pub struct Outage {
    pub host: String,
    pub since: Timestamp,
    pub destination_id: DestinationId,
    /// The names of the sources whose webhooks are waiting for it.
    pub sources: Vec<String>,
    pub waiting: i64,
}

#[derive(db::FromRow)]
struct OutageRow {
    id: DestinationId,
    url: String,
    since: Timestamp,
    #[db(json)]
    sources: Vec<String>,
    waiting: i64,
}

/// Every app that's down, longest first, with how many webhooks are waiting for it.
pub async fn outages() -> laravel::Result<Vec<Outage>> {
    let rows = db::query!(
        "SELECT d.id, d.url, d.alerted_at AS since,
                (SELECT COALESCE(json_agg(held.name ORDER BY held.name), '[]') FROM (
                     SELECT DISTINCT s.name FROM deliveries x
                     JOIN webhooks w ON w.id = x.webhook_id JOIN sources s ON s.id = w.source_id
                     WHERE x.destination_id = d.id AND x.status IN ('pending', 'retrying')
                 ) held) AS sources,
                (SELECT COUNT(*) FROM deliveries
                 WHERE destination_id = d.id AND status IN ('pending', 'retrying')) AS waiting
         FROM destinations d
         WHERE d.alerted_at IS NOT NULL
         ORDER BY d.alerted_at, d.id"
    )
    .select_as::<OutageRow>()
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| Outage {
            host: host(&row.url),
            since: row.since,
            destination_id: row.id,
            sources: row.sources,
            waiting: row.waiting,
        })
        .collect())
}

/// What a new alert was told about the apps already down.
#[derive(Debug, Default)]
pub struct CatchUp {
    pub down: usize,
    pub reached: Vec<String>,
}

/// A new alert missed the down messages already sent, so it gets one for each app still down...
///
/// Never fails: the alert is saved by now, and a send that can't get through is logged.
pub async fn catch_up(alert: &Alert) -> CatchUp {
    // An email would only be written to the log, so nothing would really be sent...
    if !alert.enabled || (alert.kind == AlertKind::Email && !mailer::delivers()) {
        return CatchUp::default();
    }

    let outages = match outages().await {
        Ok(outages) => outages,
        Err(error) => {
            tracing::error!(%error, "Couldn't load the apps that are down");
            return CatchUp::default();
        }
    };
    let down = outages.len();

    // All at once, so a dead alert URL costs one timeout rather than one per app...
    let sent = task::map(outages, down.max(1), async |outage| {
        match send_to(alert, &late_down(&outage)).await {
            Ok(()) => Ok::<_, laravel::Error>(Some(outage.host)),
            Err(error) => {
                tracing::warn!(alert.id = %alert.id, %error, "Late alert couldn't be sent");
                Ok(None)
            }
        }
    })
    .await
    .unwrap_or_default();

    CatchUp {
        down,
        reached: sent.into_iter().flatten().collect(),
    }
}

fn late_down(outage: &Outage) -> AlertMessage {
    let host = &outage.host;
    let down_since = format!(
        "{host} has been down since {}.",
        outage.since.format("%Y-%m-%d %H:%M UTC")
    );
    let from = from_names(&outage.sources);
    let body = match outage.waiting {
        0 => format!("{down_since} We'll tell you when it's back."),
        1 => format!(
            "{down_since} 1 webhook{from} is safe: Unmissed is holding it and will keep retrying. We'll tell you when it's back."
        ),
        waiting => format!(
            "{down_since} {waiting} webhooks{from} are safe: Unmissed is holding them and will keep retrying. We'll tell you when it's back."
        ),
    };

    AlertMessage {
        event: "destination.down",
        subject: format!("{host} isn't accepting webhooks"),
        body,
        url: route!(destinations::show, outage.destination_id).ok(),
    }
}

#[derive(db::FromRow)]
struct SourceName {
    name: String,
}

/// " from Stripe and GitHub": who the held webhooks came from, as it reads mid-sentence. Only
/// sources with webhooks waiting count, as a shared app is often down while just one is sending.
async fn from_sources(destination: &Destination) -> laravel::Result<String> {
    let names: Vec<String> = db::query!(
        "SELECT DISTINCT s.name FROM deliveries d
         JOIN webhooks w ON w.id = d.webhook_id JOIN sources s ON s.id = w.source_id
         WHERE d.destination_id = {destination.id} AND d.status IN ('pending', 'retrying')
         ORDER BY s.name"
    )
    .select_as::<SourceName>()
    .await?
    .into_iter()
    .map(|source| source.name)
    .collect();

    Ok(from_names(&names))
}

fn from_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => format!(" from {only}"),
        [rest @ .., last] => format!(" from {} and {last}", rest.join(", ")),
    }
}

/// Just the host, since a destination URL can carry a secret in its path or query...
pub fn host(url: &str) -> String {
    // Parsed properly, so a malformed URL can't pass part of its path or query off as the host.
    let Ok(url) = url::Url::parse(url) else {
        return String::new();
    };

    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_owned(),
        (None, _) => String::new(),
    }
}

/// Where an alert goes, safe to show anywhere: the address for an email, only the host for a URL,
/// since Slack and Discord keep their secret in the path.
pub fn shown_target(kind: AlertKind, target: &str) -> String {
    match kind {
        AlertKind::Email => target.to_owned(),
        AlertKind::Slack | AlertKind::Discord | AlertKind::Webhook => host(target),
    }
}

/// Sends to every alert that's on, logging failures so a broken alert never stops deliveries...
pub async fn send(message: &AlertMessage) {
    let alerts = match Alert::query().filter(Alert::enabled.eq(true)).get().await {
        Ok(alerts) => alerts,
        Err(error) => {
            tracing::error!(%error, "Couldn't load alerts");
            return;
        }
    };

    for alert in alerts {
        if let Err(error) = send_to(&alert, message).await {
            tracing::warn!(alert.id = %alert.id, %error, "Alert couldn't be sent");
        }
    }
}

pub async fn send_to(alert: &Alert, message: &AlertMessage) -> laravel::Result<()> {
    send_to_target(alert.kind, &alert.target, message).await
}

/// Sends to an alert's kind and target, saved or not, as a test from the form does.
pub async fn send_to_target(kind: AlertKind, target: &str, message: &AlertMessage) -> laravel::Result<()> {
    if kind == AlertKind::Email {
        mail::to(target).send(message.clone()).await?;
        return Ok(());
    }

    let response = client::post(target)
        .json(payload(kind, message))
        .timeout(5.seconds())
        .stream()
        .await?;

    // Only the status matters, so the body is never read.
    if crate::actions::deliveries::is_redirect(response.status().as_u16()) {
        return Err(laravel::Error::msg(format!(
            "the alert URL answered {} and redirected to another address. Use the final address instead.",
            response.status().as_u16()
        )));
    }
    if !response.successful() {
        return Err(laravel::Error::msg(format!(
            "the alert URL answered {}",
            response.status()
        )));
    }

    Ok(())
}

/// The body posted to an alert URL, in the shape its app renders best.
pub fn payload(kind: AlertKind, message: &AlertMessage) -> Value {
    match kind {
        AlertKind::Slack => slack(message),
        AlertKind::Discord => discord(message),
        AlertKind::Email | AlertKind::Webhook => {
            let text = match &message.url {
                Some(url) => format!("{}\n{}\n{url}", message.subject, message.body),
                None => format!("{}\n{}", message.subject, message.body),
            };

            json!({
                "event": message.event,
                "subject": message.subject,
                "message": message.body,
                "url": message.url,
                "text": text,
                "content": text,
            })
        }
    }
}

/// A link rather than a button, since a button on an incoming webhook shows Slack's warning
/// icon once clicked.
fn slack(message: &AlertMessage) -> Value {
    // Slack refuses a section over 3000 characters, and the link has to fit too.
    let mut text = format!(
        "*{}*\n{}",
        slack_escape(&clip(&message.subject, 200)),
        slack_escape(&clip(&message.body, 2400))
    );
    if let Some(url) = &message.url {
        text.push_str(&format!("\n<{url}|Open in Unmissed>"));
    }

    json!({
        "text": message.subject,
        "blocks": [{ "type": "section", "text": { "type": "mrkdwn", "text": text } }],
    })
}

fn slack_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Mentions are off, so a source named "@everyone" can't ping a whole server. The link goes in
/// the description, not the embed's own `url`, which Discord refuses for an address it doesn't
/// think is public, like a self-hosted install on `http://localhost:8080`.
fn discord(message: &AlertMessage) -> Value {
    let colour = match message.event {
        "destination.down" => 0xB91C1C,
        _ => 0x2E9BFF,
    };
    let body = clip(&message.body, 3800);
    let description = match &message.url {
        Some(url) => format!("{body}\n\n[Open in Unmissed]({url})"),
        None => body,
    };

    json!({
        "embeds": [{
            "title": clip(&message.subject, 250),
            "description": description,
            "color": colour,
        }],
        "allowed_mentions": { "parse": [] },
    })
}

/// Cuts text to at most `max` characters, so a message listing many sources still posts.
fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max.saturating_sub(1)) {
        Some((end, _)) if text.chars().count() > max => format!("{}…", &text[..end]),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::host;

    #[test]
    fn only_the_host_is_shown() {
        assert_eq!(host("https://app.example.com/hooks?token=secret"), "app.example.com");
        assert_eq!(host("http://user:pass@localhost:9099/stripe"), "localhost:9099");
        assert_eq!(host("https://example.com"), "example.com");
        assert_eq!(host("https:app.test/hooks?callback=https://secret-token"), "app.test");
        assert_eq!(host("not a url ://secret"), "");
    }
}
