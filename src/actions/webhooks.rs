use laravel::db;
use laravel::model::{create, update};

use crate::actions::{dedupe, filters, signatures};
use crate::models::{Delivery, DeliveryStatus, Destination, Source, Webhook};

pub async fn receive(
    source: &Source,
    method: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> laravel::Result<Webhook> {
    let rejection = signatures::verify(source, &headers, &body).err();

    let content_type = headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.clone());
    let size = body.len() as i64;
    let (dedupe_key, targets) = match rejection {
        Some(_) => (None, Vec::new()),
        None => {
            let event = filters::Event::new(&headers, &body);
            let destinations = source.destinations().await?;

            (
                dedupe::key(source, &event, &body),
                destinations
                    .iter()
                    .filter(|destination| filters::matches(destination, &event))
                    .map(|destination| destination.id)
                    .collect::<Vec<i64>>(),
            )
        }
    };
    let headers = serde_json::to_value(&headers)?;

    db::transaction(async |_| {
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
            size: size,
            rejection: rejection,
            dedupe_key: dedupe_key.clone(),
            duplicate_of: duplicate_of,
        })
        .await?;

        if webhook.duplicate_of.is_some() {
            return Ok(webhook);
        }

        for destination_id in &targets {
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
    .await
}

pub async fn resend(webhook: &Webhook, destinations: &[Destination]) -> laravel::Result<()> {
    for destination in destinations {
        let active = Delivery::query()
            .filter(Delivery::webhook_id.eq(webhook.id))
            .filter(Delivery::destination_id.eq(destination.id))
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
                    destination_id: destination.id,
                    status: DeliveryStatus::Pending,
                    next_attempt_at: laravel::now(),
                })
                .await?;
            }
        }
    }

    Ok(())
}
