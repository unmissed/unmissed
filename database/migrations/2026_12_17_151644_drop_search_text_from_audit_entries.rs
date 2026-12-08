use laravel::db::AnyTransaction;

// A bulk resend's search text can be a token someone looked for in webhook bodies, and the audit
// log outlives it. Entries keep only that there was a search.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE audit_entries SET details = jsonb_set(details, '{filters,searched}', 'true')
         WHERE btrim(details #>> '{filters,q}') <> ''",
    )
    .statement()
    .await?;
    tx.query("UPDATE audit_entries SET details = details #- '{filters,q}' WHERE details -> 'filters' ? 'q'")
        .statement()
        .await?;

    Ok(())
}
