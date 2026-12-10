use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("audit_entries", |table| {
            table.boolean("over_mcp").default(false);
        })
        .await
}
