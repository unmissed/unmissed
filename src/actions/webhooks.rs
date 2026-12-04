use laravel::db;
use laravel::model::{create, update};

use crate::actions::signatures;
use crate::models::{Delivery, DeliveryStatus, Source, Webhook};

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
    let headers = serde_json::to_value(&headers)?;

    db::transaction(async |_| {
        let webhook = create!(Webhook {
            source_id: source.id,
            method: method,
            headers: headers.clone(),
            body: body.clone(),
            content_type: content_type.clone(),
            size: size,
            rejection: rejection,
        })
        .await?;

        if webhook.rejection.is_none() {
            create!(Delivery {
                webhook_id: webhook.id,
                status: DeliveryStatus::Pending,
                next_attempt_at: laravel::now(),
            })
            .await?;
        }

        Ok(webhook)
    })
    .await
}

pub async fn resend(webhook: &Webhook) -> laravel::Result<()> {
    let active = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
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
                status: DeliveryStatus::Pending,
                next_attempt_at: laravel::now(),
            })
            .await?;
        }
    }

    Ok(())
}
