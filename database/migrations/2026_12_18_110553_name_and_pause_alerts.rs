use laravel::db::Transaction;

// Alerts get a name and an on/off switch. Webhook alerts already pointing at a Slack or Discord
// incoming webhook become those kinds, so they get messages those apps render properly. Slack's
// workflow triggers expect their own variables, so only incoming webhooks move.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE alerts ADD COLUMN name text, ADD COLUMN enabled boolean NOT NULL DEFAULT true",
        "UPDATE alerts SET kind = 'slack'
         WHERE kind = 'webhook' AND target ~ '^https://hooks\\.slack\\.com/services/'",
        "UPDATE alerts SET kind = 'discord'
         WHERE kind = 'webhook'
           AND target ~ '^https://(((ptb|canary)\\.)?discord\\.com|discordapp\\.com)/api/(v[0-9]+/)?webhooks/'",
        "UPDATE alerts SET name = CASE kind
             WHEN 'email' THEN 'Email'
             WHEN 'slack' THEN 'Slack'
             WHEN 'discord' THEN 'Discord'
             ELSE 'Webhook'
         END",
        "ALTER TABLE alerts ALTER COLUMN name SET NOT NULL",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
