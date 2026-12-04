use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("invites", |table| {
            table.id();
            table.string("email");
            table.string("token_hash").length(64).unique();
            table.timestamp("expires_at");
            table.timestamps();
        })
        .await
}
