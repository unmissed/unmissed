use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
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
