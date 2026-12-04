use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.integer("rate_limit").nullable();
            table.string("rate_limit_per").length(10).nullable();
        })
        .await?;

    tx.schema()
        .alter("delivery_attempts", |table| {
            table.index(["created_at"]);
        })
        .await
}
