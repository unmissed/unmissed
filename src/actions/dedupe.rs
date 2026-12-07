use laravel::db;
use laravel::prelude::*;
use sha2::{Digest, Sha256};

use crate::actions::filters::Event;
use crate::models::{DedupeBy, FilterOn, Source, WebhookId};

const WINDOW_DAYS: i64 = 7;

/// The fingerprint two copies of the same webhook share, if the source drops duplicates...
pub fn key(source: &Source, event: &Event, body: &[u8]) -> Option<String> {
    let digest = match source.dedupe_by? {
        DedupeBy::Content => Sha256::digest(body),
        DedupeBy::Id => {
            let field = source
                .dedupe_field
                .as_deref()
                .map(str::trim)
                .filter(|field| !field.is_empty())?;
            let on = source.dedupe_on.unwrap_or(FilterOn::Body);
            let id = event_id(event, on, field)?;

            // The rule is part of the key, so changing where the ID is read never matches older webhooks...
            let on = match on {
                FilterOn::Body => "body",
                FilterOn::Header => "header",
            };

            Sha256::digest(format!("{on}\0{field}\0{id}"))
        }
    };

    Some(hex::encode(digest))
}

fn event_id(event: &Event, on: FilterOn, field: &str) -> Option<String> {
    let id = event.value(on, field).or_else(|| {
        // Svix sends the Standard Webhooks headers with its own prefix...
        let svix = field
            .to_ascii_lowercase()
            .strip_prefix("webhook-")
            .map(|rest| format!("svix-{rest}"));

        svix.filter(|_| on == FilterOn::Header)
            .and_then(|svix| event.value(on, &svix))
    })?;
    let id = id.trim();

    (!id.is_empty()).then(|| id.to_owned())
}

/// Finds the first copy of this webhook, holding a lock so a simultaneous copy waits for it...
pub async fn original(source: &Source, key: &str) -> laravel::Result<Option<WebhookId>> {
    db::query!("SELECT pg_advisory_xact_lock(hashtextextended({source.id}::text || ':' || {key}, 0))")
        .statement()
        .await?;

    let since = laravel::now().timestamp().minus((WINDOW_DAYS * 24).hours());

    // Held until the copy is saved, so retention can't delete the original out from under it:
    // retention either skips it, or deletes it first and this finds nothing.
    db::query!(
        "SELECT id FROM webhooks
         WHERE source_id = {source.id} AND dedupe_key = {key} AND duplicate_of IS NULL AND created_at > {since}
         ORDER BY id LIMIT 1
         FOR KEY SHARE"
    )
    .scalar::<WebhookId>()
    .await
}
