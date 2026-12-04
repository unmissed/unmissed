use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("webhooks", |table| {
            table.string("event_type").length(80).nullable();
        })
        .await
}
