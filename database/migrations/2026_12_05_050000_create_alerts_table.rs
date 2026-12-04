use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("alerts", |table| {
            table.id();
            table.string("kind").length(10);
            table.text("target");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .alter("destinations", |table| {
            table.timestamp("alerted_at").nullable();
        })
        .await
}
