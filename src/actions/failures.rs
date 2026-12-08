//! What's failing and why: deliveries that didn't go through, grouped by destination and by the
//! response or error they got, so a broken endpoint shows up as one line rather than a thousand.

use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::agent_safe;
use crate::actions::search::{Filters, Moment};
use crate::models::{DestinationId, Source, SourceId, TeamPolicy, WebhookId};

/// The most groups a summary lists, the biggest first.
const MAX_GROUPS: i64 = 50;

/// Deliveries to one destination that failed the same way.
#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct FailureGroup {
    pub destination_id: DestinationId,
    pub url: String,
    /// The app's response status, or `None` when it couldn't be reached.
    pub status_code: Option<i32>,
    /// Why it couldn't be reached, like a timeout.
    pub error: Option<String>,
    /// Webhooks failing like this, still being retried or given up on.
    pub count: i64,
    pub retrying: i64,
    pub gave_up: i64,
    /// A recent one, to open with Show a webhook.
    pub sample_webhook_id: WebhookId,
    /// What the app answered for that one, as Unmissed keeps it: the first 2,000 characters.
    pub sample_response: Option<String>,
    pub last_failed_at: Timestamp,
    /// Where that one was sent, to cut out of its response.
    #[serde(skip)]
    pub sample_url: Option<String>,
}

/// Deliveries whose latest try failed, for webhooks received in the window: since `since`, or
/// the last 24 hours. Everyone on the team can look.
pub async fn summary(actor: &Actor, filters: &Filters) -> laravel::Result<Vec<FailureGroup>> {
    actor.authorize(TeamPolicy::view, ()).await?;

    let source_ids: Vec<SourceId> = match filters.source_id {
        Some(id) => vec![id],
        None => Source::query().pluck(Source::id).await?,
    };
    if source_ids.is_empty() {
        return Ok(Vec::new());
    }

    let since = filters
        .since
        .as_ref()
        .map_or_else(|| laravel::now().timestamp().minus(24.hours()), Moment::timestamp);
    let until = filters.until.as_ref().map(Moment::timestamp);
    let destination_id = filters.destination_id;

    // A delivery is never due before its webhook arrived, so `next_attempt_at` bounds the scan
    // to the index on status...
    let groups = db::query!(
        "WITH failing AS (
             SELECT d.id, d.webhook_id, d.destination_id, d.status, d.last_status_code, d.last_error, d.updated_at
             FROM deliveries d
             JOIN webhooks w ON w.id = d.webhook_id
             WHERE d.status IN ('failed', 'retrying') AND d.next_attempt_at >= {since}
               AND w.created_at >= {since} AND ({until}::timestamp IS NULL OR w.created_at < {until})
               AND w.source_id IN ({...source_ids})
               AND ({destination_id}::uuid IS NULL OR d.destination_id = {destination_id})
               AND NOT EXISTS (
                   SELECT 1 FROM deliveries newer
                   WHERE newer.webhook_id = d.webhook_id AND newer.destination_id = d.destination_id
                     AND newer.id > d.id
               )
         ),
         groups AS (
             SELECT destination_id, last_status_code AS status_code, last_error AS error,
                    COUNT(*) AS count,
                    COUNT(*) FILTER (WHERE status = 'retrying') AS retrying,
                    COUNT(*) FILTER (WHERE status = 'failed') AS gave_up,
                    (array_agg(id ORDER BY id DESC))[1] AS sample_delivery_id,
                    MAX(updated_at) AS last_failed_at
             FROM failing
             GROUP BY destination_id, last_status_code, last_error
             ORDER BY count DESC, destination_id, last_status_code
             LIMIT {MAX_GROUPS}
         )
         SELECT g.destination_id, dst.url, g.status_code, g.error, g.count, g.retrying, g.gave_up,
                sample.webhook_id AS sample_webhook_id, attempt.response_body AS sample_response, g.last_failed_at,
                attempt.url AS sample_url
         FROM groups g
         JOIN destinations dst ON dst.id = g.destination_id
         JOIN deliveries sample ON sample.id = g.sample_delivery_id
         LEFT JOIN LATERAL (
             SELECT response_body, url FROM delivery_attempts
             WHERE delivery_id = g.sample_delivery_id
             ORDER BY id DESC
             LIMIT 1
         ) attempt ON true
         ORDER BY g.count DESC, g.destination_id, g.status_code"
    )
    .select_as::<FailureGroup>()
    .await?;

    // Only API clients and agents see a summary, and they get only a destination's host.
    Ok(groups
        .into_iter()
        .map(|mut group| {
            if let (Some(text), Some(url)) = (&group.sample_response, &group.sample_url) {
                group.sample_response = Some(agent_safe::response(text, url));
            }
            group
        })
        .collect())
}
