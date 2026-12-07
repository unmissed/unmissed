//! Upgrading an install from numbered IDs: the migration runs on a copy of the old schema, filled
//! like a team's, in a schema of its own that the test's transaction throws away.

use app::models::{ApiTokenId, AuditEntry, DestinationId, OauthGrantId, Source, SourceId, UserId, Webhook, WebhookId};
use laravel::db::{self, sqlx::AssertSqlSafe};
use laravel::str::Uuid;
use laravel::testing::prelude::*;

mod models {
    pub use app::models::*;
}

#[path = "../database/migrations/2026_12_15_000000_use_prefixed_ids.rs"]
mod use_prefixed_ids;

async fn upgraded() -> laravel::Result<()> {
    db::query!("CREATE SCHEMA before_prefixed_ids").statement().await?;
    db::query!("SET LOCAL search_path TO before_prefixed_ids")
        .statement()
        .await?;
    for statement in include_str!("fixtures/before_prefixed_ids.sql").split(";\n") {
        if statement
            .lines()
            .any(|line| !line.trim().is_empty() && !line.starts_with("--"))
        {
            db::default_connection()?
                .query(AssertSqlSafe(statement.to_owned()))
                .statement()
                .await?;
        }
    }

    db::transaction(async |tx| use_prefixed_ids::migrate(tx).await).await
}

async fn uuid(sql: &'static str) -> laravel::Result<Uuid> {
    Ok(db::default_connection()?
        .query(sql)
        .scalar::<Uuid>()
        .await?
        .expect("a row"))
}

async fn texts(sql: &'static str) -> laravel::Result<Vec<String>> {
    db::default_connection()?.query(sql).select_as::<String>().await
}

#[laravel::test]
async fn every_key_becomes_a_uuid(_app: Application) -> laravel::Result<()> {
    upgraded().await?;

    let numbered = texts(
        "SELECT table_name || '.' || column_name FROM information_schema.columns
         WHERE table_schema = 'before_prefixed_ids' AND data_type IN ('bigint', 'integer')
           AND (column_name = 'id' OR column_name LIKE '%\\_id' OR column_name = 'duplicate_of')
         ORDER BY 1",
    )
    .await?;
    assert_eq!(numbered, Vec::<String>::new());

    let sequences = texts(
        "SELECT sequence_name::text FROM information_schema.sequences WHERE sequence_schema = 'before_prefixed_ids'",
    )
    .await?;
    assert_eq!(sequences, Vec::<String>::new());

    let leftovers = texts(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'before_prefixed_ids' AND table_name = 'prefixed_id_map'",
    )
    .await?;
    assert_eq!(leftovers, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn each_uuid_keeps_its_rows_time_and_order(_app: Application) -> laravel::Result<()> {
    upgraded().await?;

    let mismatched = texts(
        "SELECT id::text FROM webhooks
         WHERE ('x' || substr(replace(id::text, '-', ''), 1, 12))::bit(48)::bigint
               <> floor(extract(epoch FROM created_at) * 1000)::bigint
            OR substr(id::text, 15, 1) <> '7'",
    )
    .await?;
    assert_eq!(mismatched, Vec::<String>::new());

    let newest_first = texts("SELECT convert_from(body, 'UTF8') FROM webhooks ORDER BY id DESC").await?;
    assert_eq!(newest_first, ["five", "four", "three", "two", "one"]);

    let audit_newest_first = texts("SELECT action FROM audit_entries ORDER BY id DESC LIMIT 3").await?;
    assert_eq!(
        audit_newest_first,
        ["signed_in", "destination_deleted", "app_connected"]
    );

    Ok(())
}

#[laravel::test]
async fn relationships_survive(_app: Application) -> laravel::Result<()> {
    upgraded().await?;

    let stripe = Source::named("Stripe").await?.expect("Stripe");
    let stripes = Webhook::query()
        .filter(Webhook::source_id.eq(stripe.id))
        .count()
        .await?;
    assert_eq!(stripes, 4);

    let routes = texts(
        "SELECT s.name || ' -> ' || d.url FROM connections c
         JOIN sources s ON s.id = c.source_id JOIN destinations d ON d.id = c.destination_id
         ORDER BY c.id",
    )
    .await?;
    assert_eq!(
        routes,
        [
            "Stripe -> https://app.example.com/hooks",
            "Stripe -> https://billing.example.com/hooks",
            "GitHub -> https://billing.example.com/hooks",
        ]
    );

    let deliveries = texts(
        "SELECT convert_from(w.body, 'UTF8') || ' ' || d.status || ' ' || count(a.id)
         FROM deliveries d JOIN webhooks w ON w.id = d.webhook_id LEFT JOIN delivery_attempts a ON a.delivery_id = d.id
         GROUP BY d.id, w.body, d.status ORDER BY d.id",
    )
    .await?;
    assert_eq!(
        deliveries,
        ["one delivered 1", "one failed 2", "two pending 0", "five retrying 0"]
    );

    let original =
        texts("SELECT convert_from(o.body, 'UTF8') FROM webhooks w JOIN webhooks o ON o.id = w.duplicate_of").await?;
    assert_eq!(original, ["two"]);

    let owners = texts(
        "SELECT t.name || ' ' || u.email FROM api_tokens t JOIN users u ON u.id = t.user_id
         UNION ALL SELECT 'grant ' || u.email FROM oauth_grants g JOIN users u ON u.id = g.user_id
         UNION ALL SELECT 'code ' || g.client_name FROM oauth_codes c JOIN oauth_grants g ON g.id = c.grant_id
         UNION ALL SELECT t.kind || ' ' || g.client_name FROM oauth_tokens t JOIN oauth_grants g ON g.id = t.grant_id
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        owners,
        [
            "CI grace@example.com",
            "Laptop ada@example.com",
            "access Agent",
            "code Agent",
            "grant ada@example.com",
            "refresh Agent",
        ]
    );

    db::query!("DELETE FROM sources WHERE name = 'Stripe'")
        .statement()
        .await?;
    let left = texts("SELECT convert_from(body, 'UTF8') FROM webhooks ORDER BY id").await?;
    assert_eq!(left, ["five"]);

    Ok(())
}

#[laravel::test]
async fn the_audit_log_points_at_the_same_things(_app: Application) -> laravel::Result<()> {
    upgraded().await?;

    let ada: UserId = db::query!("SELECT id FROM users WHERE email = 'ada@example.com'")
        .scalar()
        .await?
        .expect("Ada");
    let stripe = SourceId::from_uuid(uuid("SELECT id FROM sources WHERE name = 'Stripe'").await?);
    let app_hooks = DestinationId::from_uuid(uuid("SELECT id FROM destinations WHERE url LIKE 'https://app.%'").await?);
    let billing =
        DestinationId::from_uuid(uuid("SELECT id FROM destinations WHERE url LIKE 'https://billing.%'").await?);
    let laptop = ApiTokenId::from_uuid(uuid("SELECT id FROM api_tokens WHERE name = 'Laptop'").await?);
    let agent = OauthGrantId::from_uuid(uuid("SELECT id FROM oauth_grants").await?);
    let four = WebhookId::from_uuid(uuid("SELECT id FROM webhooks WHERE body = 'four'").await?);

    let entries = AuditEntry::query().order_by(AuditEntry::id).get().await?;
    let entry = |action: &str| {
        entries
            .iter()
            .find(|entry| serde_json::to_value(entry.action).unwrap() == action)
            .unwrap_or_else(|| panic!("no {action} entry"))
    };

    let created = entry("source_created");
    assert_eq!(created.actor_id, Some(ada));
    assert_eq!(created.subject_id, Some(stripe.uuid()));
    assert_eq!(created.details["destination_id"], app_hooks.to_string());

    let connected = entry("destination_connected");
    assert_eq!(connected.via_id, Some(laptop.uuid()));
    assert_eq!(connected.subject_id, Some(billing.uuid()));
    assert_eq!(entry("destination_deleted").via_id, Some(agent.uuid()));
    assert_eq!(entry("app_connected").subject_id, Some(agent.uuid()));

    let resent = entry("webhook_resent");
    assert_eq!(resent.subject_id, Some(four.uuid()));
    assert_eq!(resent.subject_name.as_deref(), Some(four.to_string().as_str()));
    assert_eq!(resent.details["destination_id"], billing.to_string());
    assert_eq!(
        resent.sentence(),
        format!("grace@example.com resent webhook {four} from Stripe.")
    );
    assert!(resent.lines().contains(&format!(
        "Only to destination {billing} (https://billing.example.com/hooks)."
    )));

    let bulk = entries
        .iter()
        .filter(|entry| serde_json::to_value(entry.action).unwrap() == "webhooks_resent")
        .collect::<Vec<_>>();
    assert_eq!(bulk[0].details["filters"]["source_id"], stripe.to_string());
    assert_eq!(bulk[0].details["filters"]["destination_id"], billing.to_string());
    assert_eq!(bulk[1].subject_id, None);
    assert_eq!(
        bulk[1].details["filters"],
        serde_json::json!({ "status": "failed", "q": null, "since": null })
    );

    // Someone since removed is one person still, whether they acted or were acted on.
    let removed = entry("member_removed").subject_id;
    assert!(removed.is_some());
    assert_eq!(entry("token_created").actor_id.map(|id| id.uuid()), removed);
    assert!(entry("token_created").subject_id.is_some());
    assert!(entry("destination_deleted").subject_id.is_some());
    assert_eq!(entry("signed_in").subject_id, None);
    assert_eq!(entry("team_created").subject_id, None);

    Ok(())
}

#[laravel::test]
async fn metrics_and_sessions_carry_over(_app: Application) -> laravel::Result<()> {
    upgraded().await?;

    let metrics = texts(
        "SELECT m.metric || ' ' || coalesce(s.name, d.url, 'gone') || ' ' || m.label || ' ' || m.value
         FROM metric_counts m
         LEFT JOIN sources s ON s.id = m.subject_id AND m.metric = 'webhooks_received'
         LEFT JOIN destinations d ON d.id = m.subject_id AND m.metric <> 'webhooks_received'
         ORDER BY 1",
    )
    .await?;
    assert_eq!(
        metrics,
        [
            "deliveries_given_up https://billing.example.com/hooks  1",
            "delivery_attempts https://app.example.com/hooks success 1",
            "delivery_attempts https://billing.example.com/hooks failure 2",
            "webhooks_received Stripe accepted 4",
            "webhooks_received Stripe duplicate 1",
            "webhooks_received gone accepted 2",
        ]
    );

    let sessions = db::query!("SELECT count(*) FROM sessions").scalar::<i64>().await?;
    assert_eq!(sessions, Some(0));
    let user_id = texts(
        "SELECT data_type::text FROM information_schema.columns
         WHERE table_schema = 'before_prefixed_ids' AND table_name = 'sessions' AND column_name = 'user_id'",
    )
    .await?;
    assert_eq!(user_id, ["character varying"]);

    Ok(())
}
