use laravel::db;
use laravel::model::{create, update};

use crate::actions::{dedupe, filters, metrics, signatures};
use crate::models::{Connection, Delivery, DeliveryStatus, Source, Webhook};

/// What a secret header's value is saved as, so a team member can't read the secret from a webhook.
pub const HIDDEN: &str = "hidden";

pub async fn receive(
    source: &Source,
    method: &str,
    mut headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> laravel::Result<Webhook> {
    let rejection = signatures::verify(source, &headers, &body).err();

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
                    .collect::<Vec<i64>>(),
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
        let connected: Vec<i64> = Connection::query()
            .filter(Connection::source_id.eq(source.id))
            .pluck(Connection::destination_id)
            .await?;

        for destination_id in targets.iter().filter(|id| connected.contains(id)) {
            create!(Delivery {
                webhook_id: webhook.id,
                destination_id: *destination_id,
                status: DeliveryStatus::Pending,
                next_attempt_at: laravel::now(),
            })
            .await?;
        }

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

/// Where resending to all goes: the destinations it already went to, or else those whose filter matches...
/// Only destinations the source still sends to count.
pub async fn resend_targets(webhook: &Webhook, connections: &[Connection]) -> laravel::Result<Vec<i64>> {
    let sent_to: Vec<i64> = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .pluck(Delivery::destination_id)
        .await?;

    if !sent_to.is_empty() {
        return Ok(connections
            .iter()
            .filter(|connection| sent_to.contains(&connection.destination_id))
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
/// retention deleted it a moment ago, or none of them are connected any more.
pub async fn resend(webhook: &Webhook, destination_ids: &[i64]) -> laravel::Result<bool> {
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

        // Held until the deliveries are saved, so retention waits for this or has already won.
        if db::query!("SELECT id FROM webhooks WHERE id = {webhook.id} FOR KEY SHARE")
            .scalar::<i64>()
            .await?
            .is_none()
        {
            return Ok(false);
        }

        let connected: Vec<i64> = Connection::query()
            .filter(Connection::source_id.eq(webhook.source_id))
            .pluck(Connection::destination_id)
            .await?;
        ids.retain(|id| connected.contains(id));
        if ids.is_empty() {
            return Ok(false);
        }

        for &destination_id in &ids {
            let active = Delivery::query()
                .filter(Delivery::webhook_id.eq(webhook.id))
                .filter(Delivery::destination_id.eq(destination_id))
                .filter(Delivery::status.is_in([DeliveryStatus::Pending, DeliveryStatus::Retrying]))
                .first()
                .await?;

            match active {
                Some(mut delivery) => {
                    update!(delivery {
                        next_attempt_at: laravel::now()
                    })
                    .await?;
                }
                None => {
                    create!(Delivery {
                        webhook_id: webhook.id,
                        destination_id: destination_id,
                        status: DeliveryStatus::Pending,
                        next_attempt_at: laravel::now(),
                    })
                    .await?;
                }
            }
        }

        Ok(true)
    })
    .await
}
