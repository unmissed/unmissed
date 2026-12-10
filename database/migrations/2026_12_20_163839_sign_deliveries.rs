use laravel::db::Transaction;

// Destinations can sign what Unmissed sends them. Existing ones keep forwarding the sender's own
// signature until an Admin turns signing on, since their apps may check it. A webhook remembers
// whether it passed a signature check; those received before now never did as far as anyone knows.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.boolean("signing").default(false);
            table.boolean("allow_unchecked").default(false);
            table.text("signing_secret").nullable();
            table.text("previous_signing_secret").nullable();
            table.timestamp("secret_rotated_at").nullable();
        })
        .await?;

    tx.schema()
        .alter("webhooks", |table| {
            table.boolean("verified").default(false);
        })
        .await
}
