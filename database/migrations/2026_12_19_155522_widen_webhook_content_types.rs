use laravel::db::Transaction;

// A sender's Content-Type can run past 255 characters with its parameters, and it's forwarded as
// it came, so it's kept whole rather than refusing the webhook.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE webhooks ALTER COLUMN content_type TYPE text")
        .statement()
        .await?;

    Ok(())
}
