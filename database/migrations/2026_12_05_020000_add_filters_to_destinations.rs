use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.string("filter_on").length(10).nullable();
            table.string("filter_field").length(200).nullable();
            table.text("filter_values").nullable();
        })
        .await
}
