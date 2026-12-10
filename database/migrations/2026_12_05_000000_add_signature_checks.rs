use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("sources", |table| {
            table.string("signature_scheme").length(30).nullable();
            table.text("signing_secret").nullable();
            table.string("signature_header").length(100).nullable();
        })
        .await?;

    tx.schema()
        .alter("webhooks", |table| {
            table.text("rejection").nullable();
        })
        .await
}
