use laravel::db;
use laravel::http::client;
use laravel::mail::{self, Mailable, Message};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::deliveries;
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
         WHERE id = {destination.id} AND alerted_at IS NULL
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
    // The alert goes after the commit, when "being delivered now" is true.
    let recovered = db::transaction(async |_| {
        let now = laravel::now().timestamp();
        let closed = db::query!(
            "UPDATE destinations SET alerted_at = NULL, recovered_at = {now}
             WHERE id = {destination.id} AND alerted_at IS NOT NULL RETURNING id"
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
