use laravel::db::AnyTransaction;

// No foreign keys: an entry outlives the person, token, source or destination it names, so it
// keeps their names as they were.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_entries", |table| {
            table.id();
            table.big_integer("actor_id").nullable();
            table.string("actor_email").nullable();
            table.string("via").length(20);
            table.big_integer("via_id").nullable();
            table.string("via_name").nullable();
            table.string("action").length(50);
            table.big_integer("subject_id").nullable();
            table.text("subject_name").nullable();
            table.jsonb("changes").default("[]");
            table.jsonb("details").default("{}");
            table.timestamp("created_at").use_current();

            table.index(["actor_id", "id"]);
            table.index(["action", "id"]);
            table.index(["created_at"]);
        })
        .await
}
