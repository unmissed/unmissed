use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("metric_counts", |table| {
            table.string("metric").length(64);
            table.big_integer("subject_id");
            table.string("label").length(20);
            table.big_integer("value").default(0);
            table.primary(["metric", "subject_id", "label"]);
        })
        .await
}
