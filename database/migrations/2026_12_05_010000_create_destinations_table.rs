use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("destinations", |table| {
            table.id();
            table.foreign_id("source_id").constrained().cascade_on_delete();
            table.text("url");
            table.timestamps();
            table.index(["source_id", "id"]);
        })
        .await?;

    tx.query(
        "INSERT INTO destinations (source_id, url, created_at, updated_at)
         SELECT id, forward_url, created_at, updated_at FROM sources",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("deliveries", |table| {
            table
                .foreign_id("destination_id")
                .nullable()
                .constrained()
                .cascade_on_delete();
        })
        .await?;

    tx.query(
        "UPDATE deliveries SET destination_id = destinations.id
         FROM webhooks, destinations
         WHERE webhooks.id = deliveries.webhook_id AND destinations.source_id = webhooks.source_id",
    )
    .statement()
    .await?;

    tx.query("ALTER TABLE deliveries ALTER COLUMN destination_id SET NOT NULL")
        .statement()
        .await?;

    tx.schema()
        .alter("deliveries", |table| {
            table.index("destination_id");
        })
        .await?;

    tx.schema()
        .alter("delivery_attempts", |table| {
            table.index("delivery_id");
        })
        .await?;

    tx.schema()
        .alter("sources", |table| {
            table.drop_column("forward_url");
        })
        .await
}
