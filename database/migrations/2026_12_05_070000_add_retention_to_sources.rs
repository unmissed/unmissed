use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("sources", |table| {
            table.integer("retention_days").nullable();
        })
        .await
}
