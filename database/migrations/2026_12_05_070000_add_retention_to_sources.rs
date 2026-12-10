use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("sources", |table| {
            table.integer("retention_days").nullable();
        })
        .await
}
