use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("oauth_grants", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("client_id");
            table.string("client_name");
            table.string("redirect_host");
            table.string("scope").length(10);
            table.string("resource");
            table.timestamp("last_used_at").nullable();
            table.timestamps();

            table.index(["user_id"]);
        })
        .await?;

    tx.schema()
        .create("oauth_codes", |table| {
            table.id();
            table.foreign_id("grant_id").references("oauth_grants").cascade_on_delete();
            table.string("code_hash").length(64).unique();
            table.string("code_challenge").length(43);
            table.text("redirect_uri");
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
        })
        .await?;

    tx.schema()
        .create("oauth_tokens", |table| {
            table.id();
            table.foreign_id("grant_id").references("oauth_grants").cascade_on_delete();
            table.string("kind").length(10);
            table.string("token_hash").length(64).unique();
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamp("created_at").use_current();

            table.index(["grant_id"]);
            table.index(["expires_at"]);
        })
        .await
}
