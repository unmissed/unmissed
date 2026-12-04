use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::db;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{ApiToken, Source, Webhook};

// Bodies can be up to 25 MB each, so a catch-up never holds more than a few in memory...
const BATCH: u64 = 10;
/// How many idle polls between checks that the client and its token are still there.
const CHECK_EVERY: u32 = 15;

#[laravel::query]
pub struct StreamFrom {
    /// Picks up after this webhook, so a reconnecting CLI misses nothing...
    pub after: Option<i64>,
}

#[derive(Serialize)]
pub struct StreamedWebhook {
    pub id: i64,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub rejection: Option<String>,
    pub duplicate_of: Option<i64>,
    pub created_at: Timestamp,
}

impl From<Webhook> for StreamedWebhook {
    fn from(webhook: Webhook) -> Self {
        Self {
            id: webhook.id,
            headers: webhook.header_pairs(),
            body: STANDARD.encode(&webhook.body),
            method: webhook.method,
            rejection: webhook.rejection,
            duplicate_of: webhook.duplicate_of,
            created_at: webhook.created_at,
        }
    }
}

/// Webhooks received after `after`, oldest first...
pub async fn received_after(source_id: i64, after: i64) -> laravel::Result<Vec<Webhook>> {
    Webhook::query()
        .filter(Webhook::source_id.eq(source_id))
        .filter(Webhook::id.gt(after))
        .order_by(Webhook::id)
        .limit(BATCH)
        .get()
        .await
}

/// Streams webhooks to the `unmissed listen` CLI as they arrive.
///
/// This mirror is for local development, so it reads by id: a webhook whose insert commits after a
/// later one can be missed here. Delivery to real destinations doesn't depend on it.
pub async fn show(source: Source, Query(from): Query<StreamFrom>, request: Request) -> laravel::Result<EventStream> {
    let source_id = source.id;
    let token_hash = request.bearer_token().map(ApiToken::hash).unwrap_or_default();
    let mut after = match from.after {
        Some(after) => after,
        None => db::query!("SELECT COALESCE(MAX(id), 0) FROM webhooks WHERE source_id = {source_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    };

    Ok(EventStream::channel(async move |sender| {
        sender.send(Event::new("ready", after.to_string())).await?;
        let mut idle = 0;

        loop {
            let webhooks = received_after(source_id, after).await?;
            let caught_up = (webhooks.len() as u64) < BATCH;

            for webhook in webhooks {
                after = webhook.id;
                let data = serde_json::to_string(&StreamedWebhook::from(webhook))?;
                sender.send(Event::new("webhook", data).id(after.to_string())).await?;
            }

            if caught_up {
                idle += 1;

                // A revoked token stops getting webhooks, and a ping notices a client that left,
                // so a quiet source isn't polled for nobody...
                if idle % CHECK_EVERY == 0 {
                    if !ApiToken::query()
                        .filter(ApiToken::token_hash.eq(&token_hash))
                        .exists()
                        .await?
                    {
                        return Ok(());
                    }
                    sender.send(Event::new("ping", "")).await?;
                }

                task::sleep(1.seconds()).await;
            }
        }
    })
    .without_end_event())
}
