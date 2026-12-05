use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("audit_entries", |table| {
            table.boolean("over_mcp").default(false);
        })
        .await
}
