use laravel::db::Transaction;

// Existing invites had their link shown to copy, so none of them count as emailed.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("invites", |table| {
            table.timestamp("emailed_at").nullable();
        })
        .await
}
