use laravel::db;

const BATCH: i64 = 1000;

/// Deletes webhooks older than their source keeps them. Webhooks still waiting to be sent stay,
/// whatever their age...
pub async fn prune() -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    let mut pruned = 0;

    // Small batches keep each delete short, so incoming webhooks never wait on a long lock...
    loop {
        let deleted = db::query!(
            "DELETE FROM webhooks WHERE id IN (
                 SELECT w.id FROM webhooks w
                 JOIN sources s ON s.id = w.source_id
                 WHERE s.retention_days IS NOT NULL
                   AND w.created_at < {now} - make_interval(days => s.retention_days)
                   AND NOT EXISTS (
                       SELECT 1 FROM deliveries d
                       WHERE d.webhook_id = w.id AND d.status IN ('pending', 'retrying')
                   )
                 LIMIT {BATCH}
             )"
        )
        .delete()
        .await?;

        pruned += deleted;

        if deleted < BATCH as u64 {
            return Ok(pruned);
        }
    }
}
