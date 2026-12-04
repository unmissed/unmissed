use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("sources", |table| {
            table.id();
            table.string("name");
            table.string("token").length(64).unique();
            table.text("forward_url");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("webhooks", |table| {
            table.id();
            table.foreign_id("source_id").constrained().cascade_on_delete();
            table.string("method").length(10);
            table.jsonb("headers");
            table.binary("body");
            table.string("content_type").nullable();
            table.big_integer("size");
            table.timestamps();
            table.index(["source_id", "id"]);
        })
        .await?;

    tx.schema()
        .create("deliveries", |table| {
            table.id();
            table.foreign_id("webhook_id").constrained().cascade_on_delete();
            table.string("status").length(20);
            table.integer("attempts_count").default(0);
            table.timestamp("next_attempt_at");
            table.timestamp("locked_until").nullable();
            table.timestamp("delivered_at").nullable();
            table.integer("last_status_code").nullable();
            table.text("last_error").nullable();
            table.timestamps();
            table.index(["status", "next_attempt_at"]);
            table.index(["webhook_id", "id"]);
        })
        .await?;

    tx.schema()
        .create("delivery_attempts", |table| {
            table.id();
            table.foreign_id("delivery_id").constrained().cascade_on_delete();
            table.integer("number");
            table.text("url");
            table.integer("status_code").nullable();
            table.text("error").nullable();
            table.text("response_body").nullable();
            table.integer("duration_ms");
            table.timestamps();
        })
        .await
}
