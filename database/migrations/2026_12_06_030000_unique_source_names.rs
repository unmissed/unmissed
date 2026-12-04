use laravel::db::AnyTransaction;

// `unmissed listen` and the importer find sources by name, ignoring case, so names must be unique
// that way. Any existing duplicate gets its id added to its name.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE sources s SET name = s.name || ' (' || s.id || ')'
         WHERE EXISTS (SELECT 1 FROM sources first WHERE lower(first.name) = lower(s.name) AND first.id < s.id)",
    )
    .statement()
    .await?;

    tx.query("CREATE UNIQUE INDEX sources_name_unique ON sources (lower(name))")
        .statement()
        .await?;

    Ok(())
}
