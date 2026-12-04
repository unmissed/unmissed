use laravel::db::AnyConnection;

// Built online so upgrading a busy install never holds up incoming webhooks...
pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    // A failed concurrent build leaves an invalid index behind, so drop it before trying again.
    db.query("DROP INDEX CONCURRENTLY IF EXISTS webhooks_source_id_created_at_index")
        .statement()
        .await?;

    db.schema()
        .alter("webhooks", |table| {
            table.index(["source_id", "created_at"]).online();
        })
        .await
}
