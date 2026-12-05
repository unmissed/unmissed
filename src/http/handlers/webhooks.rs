use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::actions::filters;
use crate::models::{Delivery, DeliveryAttempt, Destination, Source, Webhook};

const MAX_SHOWN_BODY: usize = 1024 * 1024;

#[derive(Serialize)]
struct DestinationForWebhook {
    #[serde(flatten)]
    destination: Destination,
    matches: bool,
}

#[derive(Serialize)]
struct DeliveryWithAttempts {
    #[serde(flatten)]
    delivery: Delivery,
    url: Option<String>,
    attempts: Vec<DeliveryAttempt>,
}

pub async fn show(webhook: Webhook) -> laravel::Result<Page> {
    let source = Source::find_or_fail(webhook.source_id).await?;
    let connected = source.connected().await?;

    let deliveries = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::destination_id)
        .order_by(Delivery::id.desc())
        .get()
        .await?;
    // A delivery can be to a destination this source no longer sends to, so its address comes from all of them.
    let delivered_to: Vec<i64> = deliveries.iter().map(|delivery| delivery.destination_id).collect();
    let addresses = Destination::query()
        .filter(Destination::id.is_in(&delivered_to))
        .get()
        .await?;

    let mut attempts = DeliveryAttempt::query()
        .filter(DeliveryAttempt::delivery_id.is_in(deliveries.keys()))
        .order_by(DeliveryAttempt::id.desc())
        .get()
        .await?;

    let deliveries: Vec<_> = deliveries
        .into_iter()
        .map(|delivery| {
            let (mine, rest) = attempts
                .drain(..)
                .partition(|attempt| attempt.delivery_id == delivery.id);
            attempts = rest;

            DeliveryWithAttempts {
                url: addresses
                    .iter()
                    .find(|destination| destination.id == delivery.destination_id)
                    .map(|destination| destination.url.clone()),
                delivery,
                attempts: mine,
            }
        })
        .collect();

    let headers = webhook.header_pairs();
    let event = filters::Event::new(&headers, &webhook.body);
    let destinations: Vec<_> = connected
        .into_iter()
        .map(|(connection, destination)| DestinationForWebhook {
            matches: filters::matches(&connection, &event),
            destination,
        })
        .collect();
    let body = std::str::from_utf8(&webhook.body)
        .ok()
        .map(|text| text[..text.floor_char_boundary(MAX_SHOWN_BODY)].to_owned());
    let body_truncated = webhook.body.len() > MAX_SHOWN_BODY;

    Ok(inertia::render(
        "Webhooks/Show",
        props! { webhook, source, destinations, headers, body, body_truncated, deliveries },
    ))
}
