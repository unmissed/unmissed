use laravel::db::sqlx::AssertSqlSafe;
use laravel::db::{self, AnyTransaction};
use laravel::str::Uuid;
use serde_json::Value;

use crate::models::{DestinationId, SourceId, WebhookId};

// Every row's number becomes a UUID v7, shown as a prefixed ID like src_01jf3k8v9q2w7x4m5n6p8r0t1y.
// Each UUID's time is when its row was made, so newest-first lists and the cursors that page
// through them keep their order. References without a foreign key, in the audit log and the
// metrics, are converted too. One to a row since deleted gets an ID of its own, the same wherever
// it appears, so the audit log still groups a removed person's entries.
//
// Sessions hold the old numbers, so everyone signs in again.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // A version still running, like a worker not yet replaced, waits here, so it can't add a row
    // the map hasn't seen. Tables are locked before those they point to, the order its writes
    // take them in, so it rarely deadlocks with one; if it does, Postgres stops one side, and
    // either the upgrade runs again at the next start or the worker retries its job.
    let tables = TABLES
        .iter()
        .rev()
        .map(|(table, _)| *table)
        .collect::<Vec<_>>()
        .join(", ");
    run(
        tx,
        &format!("LOCK TABLE metric_counts, sessions, {tables} IN ACCESS EXCLUSIVE MODE"),
    )
    .await?;

    run(
        tx,
        "CREATE TABLE prefixed_id_map (kind text, old bigint, new uuid NOT NULL, PRIMARY KEY (kind, old))",
    )
    .await?;
    run(
        tx,
        "CREATE FUNCTION prefixed_id(kind text, old bigint) RETURNS uuid LANGUAGE sql STABLE
         AS $$ SELECT new FROM prefixed_id_map WHERE prefixed_id_map.kind = $1 AND prefixed_id_map.old = $2 $$",
    )
    .await?;

    for (table, made_at) in TABLES {
        map(tx, table, &format!("SELECT id, {made_at} FROM {table}")).await?;
    }
    for (kind, references) in references() {
        map(tx, kind, &references).await?;
    }

    for (table, column, _) in FOREIGN_KEYS {
        tx.schema()
            .alter(table, |blueprint| {
                blueprint.drop_foreign([column]);
            })
            .await?;
    }
    for (table, _) in TABLES {
        run(tx, &format!("ALTER TABLE {table} ALTER COLUMN id DROP DEFAULT")).await?;
        run(tx, &format!("DROP SEQUENCE IF EXISTS {table}_id_seq")).await?;
    }

    // One statement per table, so each is rewritten once, and its indexes are rebuilt as they were.
    for (table, _) in TABLES {
        let mut columns = vec![format!("ALTER COLUMN id TYPE uuid USING prefixed_id('{table}', id)")];
        for (_, column, parent) in FOREIGN_KEYS.iter().filter(|(child, ..)| *child == table) {
            columns.push(format!(
                "ALTER COLUMN {column} TYPE uuid USING prefixed_id('{parent}', {column})"
            ));
        }
        columns.extend(match table {
            "webhooks" => {
                vec!["ALTER COLUMN duplicate_of TYPE uuid USING prefixed_id('webhooks', duplicate_of)".to_owned()]
            }
            "audit_entries" => vec![
                "ALTER COLUMN actor_id TYPE uuid USING prefixed_id('users', actor_id)".to_owned(),
                format!("ALTER COLUMN via_id TYPE uuid USING prefixed_id({VIA_KIND}, via_id)"),
                format!("ALTER COLUMN subject_id TYPE uuid USING prefixed_id({SUBJECT_KIND}, subject_id)"),
            ],
            _ => Vec::new(),
        });
        run(tx, &format!("ALTER TABLE {table} {}", columns.join(", "))).await?;
    }
    run(
        tx,
        &format!(
            "ALTER TABLE metric_counts ALTER COLUMN subject_id TYPE uuid USING prefixed_id({METRIC_KIND}, subject_id)"
        ),
    )
    .await?;

    for (table, column, parent) in FOREIGN_KEYS {
        tx.schema()
            .alter(table, |blueprint| {
                blueprint
                    .foreign([column])
                    .references(parent, ["id"])
                    .cascade_on_delete();
            })
            .await?;
    }

    audit_details(tx).await?;

    run(tx, "DELETE FROM sessions").await?;
    run(
        tx,
        "ALTER TABLE sessions ALTER COLUMN user_id TYPE varchar(255) USING NULL",
    )
    .await?;

    run(tx, "DROP FUNCTION prefixed_id(text, bigint)").await?;
    run(tx, "DROP TABLE prefixed_id_map").await
}

/// Each table, and the column its UUIDs' time comes from. A sign-in code is only kept minutes, so
/// its expiry is close enough.
const TABLES: [(&str, &str); 14] = [
    ("users", "created_at"),
    ("sources", "created_at"),
    ("destinations", "created_at"),
    ("connections", "created_at"),
    ("webhooks", "created_at"),
    ("deliveries", "created_at"),
    ("delivery_attempts", "created_at"),
    ("alerts", "created_at"),
    ("invites", "created_at"),
    ("api_tokens", "created_at"),
    ("audit_entries", "created_at"),
    ("oauth_grants", "created_at"),
    ("oauth_codes", "expires_at"),
    ("oauth_tokens", "created_at"),
];

/// Each foreign key: the table, its column, and the table it points to. All delete with their parent.
const FOREIGN_KEYS: [(&str, &str, &str); 10] = [
    ("api_tokens", "user_id", "users"),
    ("connections", "source_id", "sources"),
    ("connections", "destination_id", "destinations"),
    ("webhooks", "source_id", "sources"),
    ("deliveries", "webhook_id", "webhooks"),
    ("deliveries", "destination_id", "destinations"),
    ("delivery_attempts", "delivery_id", "deliveries"),
    ("oauth_grants", "user_id", "users"),
    ("oauth_codes", "grant_id", "oauth_grants"),
    ("oauth_tokens", "grant_id", "oauth_grants"),
];

/// The table an audit entry's `via_id` points to.
const VIA_KIND: &str = "CASE via WHEN 'api_token' THEN 'api_tokens' WHEN 'oauth_client' THEN 'oauth_grants' END";

/// The table an audit entry's `subject_id` points to, by what was done.
const SUBJECT_KIND: &str = "CASE
    WHEN action IN ('source_created', 'source_updated', 'source_deleted', 'webhooks_resent', 'rejected_webhooks_forwarded') THEN 'sources'
    WHEN action IN ('destination_added', 'destination_connected', 'destination_updated', 'destination_disconnected', 'destination_deleted') THEN 'destinations'
    WHEN action IN ('webhook_resent', 'rejected_webhook_forwarded') THEN 'webhooks'
    WHEN action IN ('invite_sent', 'invite_cancelled') THEN 'invites'
    WHEN action IN ('member_joined', 'member_removed', 'role_changed', 'reset_link_made', 'password_changed') THEN 'users'
    WHEN action IN ('token_created', 'token_revoked') THEN 'api_tokens'
    WHEN action IN ('app_connected', 'app_disconnected', 'app_limited', 'app_access_changed') THEN 'oauth_grants'
    WHEN action IN ('alert_added', 'alert_removed') THEN 'alerts'
END";

/// The table a metric's `subject_id` points to.
const METRIC_KIND: &str = "CASE metric
    WHEN 'webhooks_received' THEN 'sources'
    WHEN 'delivery_attempts' THEN 'destinations'
    WHEN 'deliveries_given_up' THEN 'destinations'
END";

/// Every reference without a foreign key, by the table it points to, as `(old id, when)` rows.
fn references() -> Vec<(&'static str, String)> {
    let audited =
        |column: &str, condition: &str| format!("SELECT {column}, created_at FROM audit_entries WHERE {condition}");
    let subject = |kind: &'static str| (kind, audited("subject_id", &format!("({SUBJECT_KIND}) = '{kind}'")));
    let detail = |path: &str| {
        audited(
            &format!("(details #>> '{{{path}}}')::bigint"),
            &format!("jsonb_typeof(details #> '{{{path}}}') = 'number'"),
        )
    };
    let metric =
        |kind: &str| format!("SELECT subject_id, NULL::timestamp FROM metric_counts WHERE ({METRIC_KIND}) = '{kind}'");

    vec![
        ("users", audited("actor_id", "true")),
        subject("users"),
        ("api_tokens", audited("via_id", "via = 'api_token'")),
        subject("api_tokens"),
        ("oauth_grants", audited("via_id", "via = 'oauth_client'")),
        subject("oauth_grants"),
        subject("sources"),
        ("sources", detail("filters,source_id")),
        ("sources", metric("sources")),
        subject("destinations"),
        ("destinations", detail("destination_id")),
        ("destinations", detail("filters,destination_id")),
        ("destinations", metric("destinations")),
        subject("webhooks"),
        ("webhooks", "SELECT duplicate_of, created_at FROM webhooks".to_owned()),
        subject("invites"),
        subject("alerts"),
    ]
}

/// Gives each id in `rows`, `(old id, when)` pairs, a UUID v7 of its own, unless it has one. Its
/// time is the row's in milliseconds, then a count within that millisecond keeps the old order,
/// and the rest is random.
async fn map(tx: &mut AnyTransaction<'_>, kind: &str, rows: &str) -> laravel::Result<()> {
    let ms = "floor(extract(epoch FROM coalesce(min(at), now() AT TIME ZONE 'UTC')) * 1000)::bigint";
    let uuid = "(lpad(to_hex((ms << 16) | 28672), 16, '0')
                 || lpad(to_hex((2::bigint << 62) | (seq << 32) | floor(random() * 4294967296)::bigint), 16, '0'))::uuid";

    run(
        tx,
        &format!(
            "INSERT INTO prefixed_id_map (kind, old, new)
             SELECT '{kind}', old, {uuid}
             FROM (
                 SELECT old, ms, row_number() OVER (PARTITION BY ms ORDER BY old) - 1 AS seq
                 FROM (
                     SELECT old, {ms} AS ms
                     FROM ({rows}) AS found (old, at)
                     WHERE old IS NOT NULL
                       AND NOT EXISTS (SELECT 1 FROM prefixed_id_map m WHERE m.kind = '{kind}' AND m.old = found.old)
                     GROUP BY old
                 ) timed
             ) counted"
        ),
    )
    .await
}

#[derive(db::FromRow)]
struct AuditRow {
    id: Uuid,
    details: String,
    subject_id: Option<Uuid>,
    destination: Option<Uuid>,
    filter_source: Option<Uuid>,
    filter_destination: Option<Uuid>,
}

/// IDs inside an entry's details, and a resent webhook's name, which was its number.
async fn audit_details(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let rows = tx
        .query(
            "SELECT id, details::text AS details, subject_id,
                    prefixed_id('destinations', (details ->> 'destination_id')::bigint) AS destination,
                    prefixed_id('sources', (details #>> '{filters,source_id}')::bigint) AS filter_source,
                    prefixed_id('destinations', (details #>> '{filters,destination_id}')::bigint) AS filter_destination
             FROM audit_entries
             WHERE jsonb_typeof(details -> 'destination_id') = 'number'
                OR jsonb_typeof(details #> '{filters,source_id}') = 'number'
                OR jsonb_typeof(details #> '{filters,destination_id}') = 'number'
                OR (action IN ('webhook_resent', 'rejected_webhook_forwarded') AND subject_name LIKE '#%')",
        )
        .select_as::<AuditRow>()
        .await?;

    for row in rows {
        let mut details: Value = serde_json::from_str(&row.details)?;
        if let Some(id) = row.destination {
            details["destination_id"] = DestinationId::from_uuid(id).to_string().into();
        }
        if let Some(filters) = details.get_mut("filters").filter(|filters| filters.is_object()) {
            if let Some(id) = row.filter_source {
                filters["source_id"] = SourceId::from_uuid(id).to_string().into();
            }
            if let Some(id) = row.filter_destination {
                filters["destination_id"] = DestinationId::from_uuid(id).to_string().into();
            }
        }

        tx.query(
            "UPDATE audit_entries SET details = $1::jsonb,
                 subject_name = CASE WHEN action IN ('webhook_resent', 'rejected_webhook_forwarded') AND subject_name LIKE '#%'
                                     THEN coalesce($2, subject_name) ELSE subject_name END
             WHERE id = $3",
        )
        .bind(details.to_string())
        .bind(row.subject_id.map(|id| WebhookId::from_uuid(id).to_string()))
        .bind(row.id)
        .statement()
        .await?;
    }

    Ok(())
}

async fn run(tx: &mut AnyTransaction<'_>, sql: &str) -> laravel::Result<()> {
    tx.query(AssertSqlSafe(sql.to_owned())).statement().await?;

    Ok(())
}
