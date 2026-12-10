use laravel::db::Transaction;

// Remembers that a connection's filter values are a credential, so they stay hidden after the
// source's signature header changes and nothing about the filter itself shows it any more.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE connections ADD COLUMN filter_is_secret boolean NOT NULL DEFAULT false")
        .statement()
        .await?;

    Ok(())
}
