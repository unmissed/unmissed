use laravel::db;
use laravel::prelude::*;

const BATCH: i64 = 1000;
/// A webhook sent within this many hours stays, whatever its age. Rate limits and down alerts read
/// recent deliveries, so deleting a just-resent webhook would undercount one or wake the other.
const RECENTLY_SENT_HOURS: i64 = 72;

pub struct Pruned {
    pub deleted: u64,
    /// Whether old webhooks are left over because the pass hit its batch limit.
    pub more: bool,
}

/// Deletes webhooks older than their source keeps them, at most `batches` batches at a time.
/// Webhooks still waiting to be sent, sent recently, or with a copy still kept stay, whatever their
/// age, so a "duplicate of" link never points at nothing and later copies are still caught...
pub async fn prune(batches: usize) -> laravel::Result<Pruned> {
    let now = laravel::now().timestamp();
    let recently = now.minus(RECENTLY_SENT_HOURS.hours());
    let mut deleted = 0;

    // Small batches keep each delete short, so incoming webhooks never wait on a long lock.
    // SKIP LOCKED passes over a webhook that's being resent right now...
    for _ in 0..batches {
        let batch = db::query!(
            "DELETE FROM webhooks WHERE id IN (
                 SELECT w.id FROM webhooks w
                 JOIN sources s ON s.id = w.source_id
                 WHERE s.retention_days IS NOT NULL
                   AND w.created_at < {now} - make_interval(days => s.retention_days)
                   AND NOT EXISTS (
                       SELECT 1 FROM deliveries d
                       WHERE d.webhook_id = w.id
                         AND (d.status IN ('pending', 'retrying') OR d.updated_at > {recently})
                   )
                   AND NOT EXISTS (SELECT 1 FROM webhooks dup WHERE dup.duplicate_of = w.id)
                 LIMIT {BATCH}
                 FOR UPDATE OF w SKIP LOCKED
             )"
        )
        .delete()
        .await?;

        deleted += batch;

        if batch < BATCH as u64 {
            return Ok(Pruned { deleted, more: false });
        }
    }

    Ok(Pruned { deleted, more: true })
}
