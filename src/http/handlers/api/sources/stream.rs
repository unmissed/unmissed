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
/// How long a skipped id is watched for a webhook whose insert commits late.
const LATE_SECONDS: i64 = 30;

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

/// Where a stream is in a source's webhooks.
///
/// Ids are handed out when an insert starts, not when it commits, so a webhook can show up after
/// one with a higher id. The ids skipped over are watched for a while, and a webhook that lands in
/// one is still sent.
pub struct Cursor {
    pub after: i64,
    gaps: Vec<Gap>,
}

/// Ids between `above` and `below`, not seen yet, that a late commit could still fill.
struct Gap {
    above: i64,
    below: i64,
    until: Timestamp,
}

impl Cursor {
    pub fn new(after: i64) -> Self {
        Self {
            after,
            gaps: Vec::new(),
        }
    }

    /// The next webhooks to send: any that committed late, then new ones in order. The second
    /// value says whether new ones were left over for the next call.
    pub async fn next(&mut self, source_id: i64) -> laravel::Result<(Vec<Webhook>, bool)> {
        let now = laravel::now().timestamp();
        self.gaps.retain(|gap| gap.until > now);

        let mut webhooks = self.late(source_id).await?;
        let new = received_after(source_id, self.after).await?;
        let more = new.len() as u64 == BATCH;

        for webhook in &new {
            if webhook.id > self.after + 1 {
                self.gaps.push(Gap {
                    above: self.after,
                    below: webhook.id,
                    until: now.plus(LATE_SECONDS.seconds()),
                });
            }
            self.after = webhook.id;
        }
        webhooks.extend(new);

        Ok((webhooks, more))
    }

    async fn late(&mut self, source_id: i64) -> laravel::Result<Vec<Webhook>> {
        let (Some(above), Some(below)) = (
            self.gaps.iter().map(|gap| gap.above).min(),
            self.gaps.iter().map(|gap| gap.below).max(),
        ) else {
            return Ok(Vec::new());
        };

        // Ids only, from the index, since most of the span is webhooks already sent.
        let ids: Vec<i64> = Webhook::query()
            .filter(Webhook::source_id.eq(source_id))
            .filter(Webhook::id.gt(above))
            .filter(Webhook::id.lt(below))
            .pluck(Webhook::id)
            .await?
            .into_iter()
            .filter(|id| self.gaps.iter().any(|gap| gap.above < *id && *id < gap.below))
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        for id in &ids {
            let Some(index) = self.gaps.iter().position(|gap| gap.above < *id && *id < gap.below) else {
                continue;
            };
            let gap = self.gaps.remove(index);
            self.gaps.push(Gap {
                above: gap.above,
                below: *id,
                until: gap.until,
            });
            self.gaps.push(Gap {
                above: *id,
                below: gap.below,
                until: gap.until,
            });
        }
        self.gaps.retain(|gap| gap.below > gap.above + 1);

        Webhook::query()
            .filter(Webhook::id.is_in(ids))
            .order_by(Webhook::id)
            .get()
            .await
    }
}

/// Streams webhooks to the `unmissed listen` CLI as they arrive.
pub async fn show(source: Source, Query(from): Query<StreamFrom>, request: Request) -> laravel::Result<EventStream> {
    let source_id = source.id;
    let token_hash = request.bearer_token().map(ApiToken::hash).unwrap_or_default();
    let after = match from.after {
        Some(after) => after,
        None => db::query!("SELECT COALESCE(MAX(id), 0) FROM webhooks WHERE source_id = {source_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    };

    Ok(EventStream::channel(async move |sender| {
        sender.send(Event::new("ready", after.to_string())).await?;
        let mut cursor = Cursor::new(after);
        let mut idle = 0;

        loop {
            let (webhooks, more) = cursor.next(source_id).await?;

            for webhook in webhooks {
                let id = webhook.id.to_string();
                let data = serde_json::to_string(&StreamedWebhook::from(webhook))?;
                sender.send(Event::new("webhook", data).id(id)).await?;
            }

            if !more {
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
