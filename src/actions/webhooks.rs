use laravel::db;
use laravel::model::create;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::{agent_safe, dedupe, deliveries, destinations, filters, metrics, signatures};
use crate::models::{
    AuditAction, Connection, Delivery, DeliveryAttempt, DeliveryStatus, Destination, DestinationId, Role, Source,
    StopReason, TeamPolicy, Webhook, WebhookId,
};

/// What a secret header's value is saved as, so a team member can't read the secret from a webhook.
pub const HIDDEN: &str = "hidden";

pub async fn receive(
    source: &Source,
    method: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> laravel::Result<Webhook> {
    let rejection = signatures::verify(source, &headers, &body).err();
    let verified = rejection.is_none() && source.checks_signatures();

    store(source, method, headers, body, rejection, verified).await
}

/// A webhook Unmissed makes itself, so a source's setup can be tried end to end. It counts as
/// checked, since no one else could have sent it, so it reaches a destination that takes only
/// checked webhooks too.
pub async fn send_test(actor: &Actor, source: &Source) -> laravel::Result<Webhook> {
    actor.authorize(TeamPolicy::resend, ()).await?;

    let body = serde_json::to_vec(&json!({
        "type": "unmissed.test",
        "message": format!("A test webhook from Unmissed for {}.", source.name),
        // Two tests are two webhooks, not a duplicate of the first.
        "sent_at": laravel::now().to_string(),
    }))?;
    let headers = vec![
        ("content-type".to_owned(), "application/json".to_owned()),
        ("user-agent".to_owned(), "Unmissed".to_owned()),
    ];
    let webhook = store(source, "POST", headers, body, None, true).await?;
    audit::record(
        Some(actor),
        Entry::new(AuditAction::TestWebhookSent)
            .on(webhook.id, webhook.id.to_string())
            .details(json!({ "source": source.name })),
    )
    .await?;

    Ok(webhook)
}

async fn store(
    source: &Source,
    method: &str,
    mut headers: Vec<(String, String)>,
    body: Vec<u8>,
    rejection: Option<&'static str>,
    verified: bool,
) -> laravel::Result<Webhook> {
    let content_type = headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.clone());
    let size = body.len() as i64;
    let event = filters::Event::new(&headers, &body);
    let event_type = event.event_type(source.signature_scheme);
    let (dedupe_key, targets) = match rejection {
        Some(_) => (None, Vec::new()),
        None => {
            let connections = source.connections().await?;

            (
                dedupe::key(source, &event, &body),
                connections
                    .iter()
                    .filter(|connection| filters::matches(connection, &event))
                    .map(|connection| connection.destination_id)
                    .collect::<Vec<DestinationId>>(),
            )
        }
    };
    // Any header holding the secret is hidden too, like one still sent under a header's old name.
    if let Some(secret_header) = source.secret_header() {
        let secret = source.secret().readable().filter(|secret| !secret.is_empty());
        for (name, value) in headers.iter_mut() {
            let holds_secret = secret
                .as_deref()
                .is_some_and(|secret| signatures::same_secret(secret, value.trim()));
            if name.eq_ignore_ascii_case(secret_header) || holds_secret {
                *value = HIDDEN.to_owned();
            }
        }
    }
    let headers = serde_json::to_value(&headers)?;

    let webhook = db::transaction(async |_| {
        let duplicate_of = match &dedupe_key {
            Some(key) => dedupe::original(source, key).await?,
            None => None,
        };

        let webhook = create!(Webhook {
            source_id: source.id,
            method: method,
            headers: headers.clone(),
            body: body.clone(),
            content_type: content_type.clone(),
            event_type: event_type.clone(),
            size: size,
            rejection: rejection,
            verified: verified,
            dedupe_key: dedupe_key.clone(),
            duplicate_of: duplicate_of,
        })
        .await?;

        if webhook.duplicate_of.is_some() {
            return Ok(webhook);
        }

        // A disconnect locks the destination first, so a source that just left it doesn't queue to it,
        // and one deleted since the connections were read isn't a missing key that loses the webhook.
        for &destination_id in &targets {
            db::query!("SELECT id FROM destinations WHERE id = {destination_id} FOR KEY SHARE")
                .statement()
                .await?;
        }
        let connected: Vec<DestinationId> = Connection::query()
            .filter(Connection::source_id.eq(source.id))
            .pluck(Connection::destination_id)
            .await?;

        let sends: Vec<(WebhookId, DestinationId)> = targets
            .iter()
            .filter(|id| connected.contains(id))
            .map(|&destination_id| (webhook.id, destination_id))
            .collect();
        deliveries::queue(&sends).await?;

        Ok(webhook)
    })
    .await?;

    // Counted after the commit, so a busy source's counter row is never locked for a whole insert...
    let outcome = match (&webhook.rejection, webhook.duplicate_of) {
        (Some(_), _) => "rejected",
        (None, Some(_)) => "duplicate",
        (None, None) => "accepted",
    };
    metrics::count(metrics::RECEIVED, source.id, outcome).await;

    Ok(webhook)
}

/// Where resending goes when no destination is picked. A webhook sent before goes to the
/// destinations that didn't get it, or, when every one did, to all of them again. One never sent
/// goes to those whose filter matches. Only destinations the source still sends to count.
pub async fn resend_targets(webhook: &Webhook, connections: &[Connection]) -> laravel::Result<Vec<DestinationId>> {
    let latest = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::destination_id)
        .order_by(Delivery::id.desc())
        .get()
        .await?;
    let mut latest: Vec<&Delivery> = latest.iter().collect();
    latest.dedup_by_key(|delivery| delivery.destination_id);

    if !latest.is_empty() {
        let connected = |delivery: &&&Delivery| {
            connections
                .iter()
                .any(|connection| connection.destination_id == delivery.destination_id)
        };
        // A destination since disconnected can't be resent to, so it doesn't stop the rest getting it again.
        let unfinished = latest
            .iter()
            .filter(connected)
            .any(|delivery| delivery.status != DeliveryStatus::Delivered);

        return Ok(connections
            .iter()
            .filter(|connection| {
                latest.iter().any(|delivery| {
                    delivery.destination_id == connection.destination_id
                        && (!unfinished || delivery.status != DeliveryStatus::Delivered)
                })
            })
            .map(|connection| connection.destination_id)
            .collect());
    }

    let headers = webhook.header_pairs();
    let event = filters::Event::new(&headers, &webhook.body);

    Ok(connections
        .iter()
        .filter(|connection| filters::matches(connection, &event))
        .map(|connection| connection.destination_id)
        .collect())
}

/// Sends a webhook again, to those of the destinations its source still sends to. Returns false when
/// retention deleted it a moment ago, or none of them are connected any more or take it.
pub async fn resend(webhook: &Webhook, destination_ids: &[DestinationId]) -> laravel::Result<bool> {
    db::transaction(async |_| {
        // Destinations first and in id order, as a source delete locks them, so the two can't deadlock.
        // A disconnect locks the destination too, so it either clears what this queues or this sees it gone.
        let mut ids = destination_ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        for &id in &ids {
            db::query!("SELECT id FROM destinations WHERE id = {id} FOR KEY SHARE")
                .statement()
                .await?;
        }

        // Held until the deliveries are saved, so retention waits for this or has already won. Another
        // resend of this webhook waits too, then finds what this queued rather than queueing it twice.
        if db::query!("SELECT id FROM webhooks WHERE id = {webhook.id} FOR NO KEY UPDATE")
            .scalar::<WebhookId>()
            .await?
            .is_none()
        {
            return Ok(false);
        }

        let connected: Vec<DestinationId> = Connection::query()
            .filter(Connection::source_id.eq(webhook.source_id))
            .pluck(Connection::destination_id)
            .await?;
        ids.retain(|id| connected.contains(id));
        if ids.is_empty() {
            return Ok(false);
        }

        let sends: Vec<(WebhookId, DestinationId)> =
            ids.iter().map(|&destination_id| (webhook.id, destination_id)).collect();

        Ok(!deliveries::queue(&sends).await?.is_empty())
    })
    .await
}

/// A destination the webhook's source sends to now, and whether its filter lets this webhook through.
#[derive(Debug, Serialize)]
pub struct DestinationForWebhook {
    #[serde(flatten)]
    pub destination: Destination,
    pub matches: bool,
    /// Whether the destination turns it away, as it signs and this webhook's signature wasn't checked.
    pub refused: bool,
}

/// One destination's delivery, newest attempt first.
#[derive(Debug, Serialize)]
pub struct DeliveryWithAttempts {
    #[serde(flatten)]
    pub delivery: Delivery,
    /// Where it went. A delivery can be to a destination the source no longer sends to.
    pub url: Option<String>,
    /// Why Unmissed stopped it, when it didn't give up on its own.
    pub stop_reason: Option<StopReason>,
    pub attempts: Vec<DeliveryAttempt>,
}

/// Everything about one webhook: where it can go, and every delivery and its attempts.
#[derive(Debug)]
pub struct Details {
    pub webhook: Webhook,
    pub source: Source,
    pub destinations: Vec<DestinationForWebhook>,
    pub deliveries: Vec<DeliveryWithAttempts>,
}

/// One webhook, with every destination's deliveries and responses. Everyone on the team can look.
pub async fn show(actor: &Actor, webhook: Webhook) -> laravel::Result<Details> {
    actor.authorize(TeamPolicy::view, ()).await?;

    let source = Source::find_or_fail(webhook.source_id).await?;
    let connected = source.connected().await?;

    let deliveries = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::destination_id)
        .order_by(Delivery::id.desc())
        .get()
        .await?;
    let delivered_to: Vec<DestinationId> = deliveries.iter().map(|delivery| delivery.destination_id).collect();
    let addresses = Destination::query()
        .filter(Destination::id.is_in(&delivered_to))
        .get()
        .await?;

    let mut attempts = DeliveryAttempt::query()
        .filter(DeliveryAttempt::delivery_id.is_in(deliveries.keys()))
        .order_by(DeliveryAttempt::id.desc())
        .get()
        .await?;

    let deliveries = deliveries
        .into_iter()
        .map(|mut delivery| {
            let (mine, rest): (Vec<DeliveryAttempt>, _) = attempts
                .drain(..)
                .partition(|attempt| attempt.delivery_id == delivery.id);
            attempts = rest;
            let stop_reason = delivery.stop_reason();
            delivery.last_error = delivery.last_error.map(|text| destinations::error(actor, &text));

            DeliveryWithAttempts {
                stop_reason,
                url: addresses
                    .iter()
                    .find(|destination| destination.id == delivery.destination_id)
                    .map(|destination| destinations::url(actor, &destination.url)),
                delivery,
                attempts: mine
                    .into_iter()
                    .map(|mut attempt| {
                        attempt.response_body = attempt
                            .response_body
                            .map(|text| destinations::response(actor, &text, &attempt.url));
                        attempt.url = destinations::url(actor, &attempt.url);
                        attempt.error = attempt.error.map(|text| destinations::error(actor, &text));
                        attempt
                    })
                    .collect(),
            }
        })
        .collect();

    let headers = webhook.header_pairs();
    let event = filters::Event::new(&headers, &webhook.body);
    let destinations = connected
        .into_iter()
        .map(|(connection, destination)| DestinationForWebhook {
            matches: filters::matches(&connection, &event),
            refused: destination.refuses(&webhook),
            destination: destinations::shown(actor, destination),
        })
        .collect();

    Ok(Details {
        webhook,
        source,
        destinations,
        deliveries,
    })
}

/// A webhook's headers as the app shows them to `actor`. Admins see every value. Everyone else
/// sees credentials hidden, as the API and agents do.
pub fn headers_for(actor: &Actor, webhook: &Webhook, source: &Source) -> Vec<(String, String)> {
    if actor.role() == Role::Admin {
        webhook.header_pairs()
    } else {
        agent_safe::headers(webhook.header_pairs(), source.signature_header.as_deref())
    }
}
