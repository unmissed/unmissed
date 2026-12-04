use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("sources", |table| {
            table.string("dedupe_by").length(10).nullable();
            table.string("dedupe_on").length(10).nullable();
            table.string("dedupe_field").length(200).nullable();
        })
        .await?;

    tx.schema()
        .alter("webhooks", |table| {
            table.string("dedupe_key").length(64).nullable();
            table.big_integer("duplicate_of").nullable();
            table.index(["source_id", "dedupe_key"]);
        })
        .await
}
