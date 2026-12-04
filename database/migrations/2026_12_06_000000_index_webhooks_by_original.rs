use laravel::db::AnyConnection;

// Retention checks whether an old webhook still has copies; only the few duplicates are indexed.
pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    db.query("DROP INDEX CONCURRENTLY IF EXISTS webhooks_duplicate_of_index")
        .statement()
        .await?;

    db.query("CREATE INDEX CONCURRENTLY webhooks_duplicate_of_index ON webhooks (duplicate_of) WHERE duplicate_of IS NOT NULL")
        .statement()
        .await
        .map(|_| ())
}
