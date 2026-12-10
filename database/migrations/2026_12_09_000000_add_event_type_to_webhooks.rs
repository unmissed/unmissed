use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("webhooks", |table| {
            table.string("event_type").length(80).nullable();
        })
        .await
}
