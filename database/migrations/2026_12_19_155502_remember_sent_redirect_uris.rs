use laravel::db::Transaction;

// Remembers whether the app named its redirect_uri when it asked for a code, since then it must
// send the same one to trade the code for tokens (OAuth 2.1). Codes last minutes, so any made
// before this are held to it too.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE oauth_codes ADD COLUMN redirect_uri_sent boolean NOT NULL DEFAULT true")
        .statement()
        .await?;

    Ok(())
}
