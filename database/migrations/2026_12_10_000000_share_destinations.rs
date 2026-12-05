use laravel::db::AnyTransaction;

// A destination no longer belongs to one source: each source it serves gets a connection, which
// holds that source's filter. Destination ids stay the same, so deliveries and alerts carry over.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("connections", |table| {
            table.id();
            table.foreign_id("source_id").constrained().cascade_on_delete();
            table.foreign_id("destination_id").constrained().cascade_on_delete();
            table.string("filter_on").length(10).nullable();
            table.string("filter_field").length(200).nullable();
            table.text("filter_values").nullable();
            table.timestamps();
            table.unique(["source_id", "destination_id"]);
            table.index("destination_id");
        })
        .await?;

    tx.query(
        "INSERT INTO connections (source_id, destination_id, filter_on, filter_field, filter_values, created_at, updated_at)
         SELECT source_id, id, filter_on, filter_field, filter_values, created_at, updated_at FROM destinations",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("destinations", |table| {
            table.drop_column("source_id");
            table.drop_column("filter_on");
            table.drop_column("filter_field");
            table.drop_column("filter_values");
        })
        .await
}
