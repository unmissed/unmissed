use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.timestamp("recovered_at").nullable();
        })
        .await
}
