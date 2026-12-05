use laravel::db::AnyConnection;

// A destination's page lists its newest deliveries, from every source sending there.
pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    db.query("DROP INDEX CONCURRENTLY IF EXISTS deliveries_destination_id_id_index")
        .statement()
        .await?;

    db.query("CREATE INDEX CONCURRENTLY deliveries_destination_id_id_index ON deliveries (destination_id, id)")
        .statement()
        .await
        .map(|_| ())
}
