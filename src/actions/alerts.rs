use laravel::db;
use laravel::http::client;
use laravel::mail::{self, Mailable, Message};
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::actions::{deliveries, mailer};
use crate::http::handlers::sources;
use crate::models::{Alert, AlertKind, Delivery, Destination, Source};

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
    .update_returning_all_as::<i64>()
    .await?;

    if opened.is_empty() {
        return Ok(());
    }

    let source = Source::find_or_fail(destination.source_id).await?;
    let host = host(&destination.url);

    send(&AlertMessage {
        event: "destination.down",
        subject: format!("{host} isn't accepting webhooks"),
        body: format!(
            "{host} has failed {} times in a row ({problem}). Webhooks from {} are safe: Unmissed is holding them and will keep retrying. We'll tell you when it's back.",
            delivery.attempts_count, source.name
        ),
        url: route!(sources::show, &source).ok(),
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
        .update_returning_all_as::<i64>()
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

    let source = Source::find_or_fail(destination.source_id).await?;
    let host = host(&destination.url);

    send(&AlertMessage {
        event: "destination.recovered",
        subject: format!("{host} is back"),
        body: format!(
            "{host} is accepting webhooks again. Anything held from {} is being delivered now.",
            source.name
        ),
        url: route!(sources::show, &source).ok(),
    })
    .await;

    Ok(())
}

/// An app that isn't accepting webhooks right now, shown by its host only...
#[derive(Clone, Debug, Serialize)]
pub struct Outage {
    pub host: String,
    pub since: Timestamp,
    pub source_id: i64,
    pub source_name: String,
    pub waiting: i64,
}

#[derive(db::FromRow)]
struct OutageRow {
    url: String,
    since: Timestamp,
    source_id: i64,
    source_name: String,
    waiting: i64,
}

/// Every app that's down, longest first, with how many webhooks are waiting for it.
pub async fn outages() -> laravel::Result<Vec<Outage>> {
    let rows = db::query!(
        "SELECT d.url, d.alerted_at AS since, s.id AS source_id, s.name AS source_name,
                (SELECT COUNT(*) FROM deliveries
                 WHERE destination_id = d.id AND status IN ('pending', 'retrying')) AS waiting
         FROM destinations d JOIN sources s ON s.id = d.source_id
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
            source_id: row.source_id,
            source_name: row.source_name,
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
    if alert.kind == AlertKind::Email && !mailer::delivers() {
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
                tracing::warn!(alert.id = alert.id, %error, "Late alert couldn't be sent");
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
    let body = match outage.waiting {
        0 => format!("{down_since} We'll tell you when it's back."),
        1 => format!(
            "{down_since} 1 webhook from {} is safe: Unmissed is holding it and will keep retrying. We'll tell you when it's back.",
            outage.source_name
        ),
        waiting => format!(
            "{down_since} {waiting} webhooks from {} are safe: Unmissed is holding them and will keep retrying. We'll tell you when it's back.",
            outage.source_name
        ),
    };

    AlertMessage {
        event: "destination.down",
        subject: format!("{host} isn't accepting webhooks"),
        body,
        url: route!(sources::show, outage.source_id).ok(),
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

/// Sends to every alert, logging failures so a broken alert never stops deliveries...
pub async fn send(message: &AlertMessage) {
    let alerts = match Alert::query().get().await {
        Ok(alerts) => alerts,
        Err(error) => {
            tracing::error!(%error, "Couldn't load alerts");
            return;
        }
    };

    for alert in alerts {
        if let Err(error) = send_to(&alert, message).await {
            tracing::warn!(alert.id = alert.id, %error, "Alert couldn't be sent");
        }
    }
}

pub async fn send_to(alert: &Alert, message: &AlertMessage) -> laravel::Result<()> {
    match alert.kind {
        AlertKind::Email => {
            mail::to(alert.target.as_str()).send(message.clone()).await?;
        }
        AlertKind::Webhook => {
            let text = match &message.url {
                Some(url) => format!("{}\n{}\n{url}", message.subject, message.body),
                None => format!("{}\n{}", message.subject, message.body),
            };
            let response = client::post(&alert.target)
                .json(json!({
                    "event": message.event,
                    "subject": message.subject,
                    "message": message.body,
                    "url": message.url,
                    "text": text,
                    "content": text,
                }))
                .timeout(5.seconds())
                .await?;

            if !response.status().is_success() {
                return Err(laravel::Error::msg(format!(
                    "the alert URL answered {}",
                    response.status()
                )));
            }
        }
    }

    Ok(())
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
