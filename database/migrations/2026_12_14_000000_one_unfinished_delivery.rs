use laravel::db::AnyConnection;

// A webhook waits to go to a destination at most once, so two resends at once can't both queue it.
// Older duplicates are settled first: ones never tried are dropped, and ones tried keep their
// attempts, as failed. The newest stays, as it's the one each page shows.
pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    db.query("DROP INDEX CONCURRENTLY IF EXISTS deliveries_one_unfinished_unique")
        .statement()
        .await?;

    db.query(
        "DELETE FROM deliveries d
         WHERE d.status IN ('pending', 'retrying') AND d.attempts_count = 0
           AND EXISTS (
               SELECT 1 FROM deliveries newer
               WHERE newer.webhook_id = d.webhook_id AND newer.destination_id = d.destination_id
                 AND newer.status IN ('pending', 'retrying') AND newer.id > d.id
           )",
    )
    .statement()
    .await?;
    db.query(
        "UPDATE deliveries d SET status = 'failed', locked_until = NULL,
                last_error = 'Replaced by a newer resend to this destination.',
                updated_at = now() AT TIME ZONE 'UTC'
         WHERE d.status IN ('pending', 'retrying')
           AND EXISTS (
               SELECT 1 FROM deliveries newer
               WHERE newer.webhook_id = d.webhook_id AND newer.destination_id = d.destination_id
                 AND newer.status IN ('pending', 'retrying') AND newer.id > d.id
           )",
    )
    .statement()
    .await?;

    db.query(
        "CREATE UNIQUE INDEX CONCURRENTLY deliveries_one_unfinished_unique ON deliveries (webhook_id, destination_id)
         WHERE status IN ('pending', 'retrying')",
    )
    .statement()
    .await
    .map(|_| ())
}
