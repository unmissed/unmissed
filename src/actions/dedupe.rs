use laravel::db;
use laravel::prelude::*;
use sha2::{Digest, Sha256};

use crate::actions::filters::Event;
use crate::models::{DedupeBy, FilterOn, Source, Webhook};

const WINDOW_DAYS: i64 = 7;

/// The fingerprint two copies of the same webhook share, if the source drops duplicates...
pub fn key(source: &Source, event: &Event, body: &[u8]) -> Option<String> {
    let digest = match source.dedupe_by? {
        DedupeBy::Content => Sha256::digest(body),
        DedupeBy::Id => {
            let field = source.dedupe_field.as_deref().filter(|field| !field.is_empty())?;
            let id = event.value(source.dedupe_on.unwrap_or(FilterOn::Body), field)?;

            Sha256::digest(id.as_bytes())
        }
    };

    Some(hex::encode(digest))
}

/// Finds the first copy of this webhook, holding a lock so a simultaneous copy waits for it...
pub async fn original(source: &Source, key: &str) -> laravel::Result<Option<i64>> {
    db::query!("SELECT pg_advisory_xact_lock(hashtextextended({key}, {source.id}))")
        .statement()
        .await?;

    let since = laravel::now().timestamp().minus((WINDOW_DAYS * 24).hours());

    Ok(Webhook::query()
        .filter(Webhook::source_id.eq(source.id))
        .filter(Webhook::dedupe_key.eq(key))
        .filter(Webhook::duplicate_of.is_null())
        .filter(Webhook::created_at.gt(since))
        .order_by(Webhook::id)
        .first()
        .await?
        .map(|webhook| webhook.id))
}
