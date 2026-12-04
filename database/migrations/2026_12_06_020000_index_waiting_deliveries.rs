use laravel::db::AnyConnection;

// Each scrape counts the waiting deliveries per destination; only those few are indexed.
pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    db.query("DROP INDEX CONCURRENTLY IF EXISTS deliveries_waiting_index")
        .statement()
        .await?;

    db.query(
        "CREATE INDEX CONCURRENTLY deliveries_waiting_index ON deliveries (destination_id, created_at)
         WHERE status IN ('pending', 'retrying')",
    )
    .statement()
    .await
    .map(|_| ())
}
