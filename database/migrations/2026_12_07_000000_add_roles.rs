use laravel::db::AnyTransaction;

// Everyone could change everything before roles, so existing users keep that as admins.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.string("role").length(10).default("member");
        })
        .await?;

    tx.query("UPDATE users SET role = 'admin'").statement().await?;

    tx.schema()
        .alter("invites", |table| {
            table.string("role").length(10).default("member");
        })
        .await
}
