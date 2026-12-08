use laravel::db::AnyConnection;

// The listen stream follows commits, not IDs: an ID is made before its insert commits, so a webhook
// can commit after one with a higher ID. `txid` is the transaction that inserted the webhook, and
// `snapshot` which others had committed when it did. Older webhooks keep both empty and are never
// streamed again. Columns without a default and an online index never hold up incoming webhooks.
pub async fn migrate(db: &AnyConnection) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE webhooks ADD COLUMN IF NOT EXISTS txid xid8, ADD COLUMN IF NOT EXISTS snapshot pg_snapshot",
        "ALTER TABLE webhooks ALTER COLUMN txid SET DEFAULT pg_current_xact_id(),
             ALTER COLUMN snapshot SET DEFAULT pg_current_snapshot()",
        // A failed concurrent build leaves an invalid index behind, so drop it before trying again.
        "DROP INDEX CONCURRENTLY IF EXISTS webhooks_source_id_txid_index",
        "CREATE INDEX CONCURRENTLY webhooks_source_id_txid_index ON webhooks (source_id, txid, id)",
    ] {
        db.query(statement).statement().await?;
    }

    Ok(())
}
