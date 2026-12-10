use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.timestamp("last_delivered_at").nullable();
        })
        .await?;

    tx.query(
        "UPDATE destinations d SET last_delivered_at = (
             SELECT MAX(delivered_at) FROM deliveries WHERE destination_id = d.id
         )",
    )
    .statement()
    .await?;

    Ok(())
}
