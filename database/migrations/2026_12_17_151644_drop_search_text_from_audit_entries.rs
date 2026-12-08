use laravel::db::AnyTransaction;

// A bulk resend's search text can be a token someone looked for in webhook bodies, and the audit
// log outlives it. Entries keep only that there was a search. The lock lets a resend already
// being written finish first, and the check refuses one from a server still running the old code,
// whose resend then rolls back with it.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "LOCK TABLE audit_entries IN ACCESS EXCLUSIVE MODE",
        "UPDATE audit_entries SET details = jsonb_set(details, '{filters,searched}', 'true')
         WHERE details #>> '{filters,q}' ~ '\\S'",
        "UPDATE audit_entries SET details = details #- '{filters,q}' WHERE details -> 'filters' ? 'q'",
        // On the value, since the old code writes `"q": null` for a resend without a search.
        "ALTER TABLE audit_entries ADD CONSTRAINT audit_entries_keep_no_search_text
         CHECK (details #>> '{filters,q}' IS NULL)",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
