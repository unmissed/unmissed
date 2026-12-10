use laravel::db::Transaction;

// Deleting a source, or a failure landing as it was disconnected, could leave a destination no
// source sends to marked down. Nothing goes there to bring it back, so it would show as down for good.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE destinations d SET alerted_at = NULL
         WHERE d.alerted_at IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM connections c WHERE c.destination_id = d.id)",
    )
    .statement()
    .await?;

    Ok(())
}
