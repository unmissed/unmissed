use std::time::Duration;

use app::actions::webhooks;
use app::http::handlers::api::sources::stream::{Cursor, Snapshot, StreamedWebhook};
use app::models::{ApiToken, Source, SourceId, User, Webhook, WebhookId};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::str::Uuid;
use laravel::testing::prelude::*;

async fn token_for(app: &Application, user: &User) -> laravel::Result<String> {
    let page = app
        .post("/tokens")
        .acting_as(user)
        .form([("name", "My laptop")])
        .await
        .assert_inertia();

    let token = serde_json::to_value(page.page())?["flash"]["token"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(token.starts_with("unm_"), "the new token is shown once");
    let again = app.get("/tokens").acting_as(user).await.assert_inertia();
    assert!(
        serde_json::to_value(again.page())?["flash"]["token"].is_null(),
        "and never again"
    );

    Ok(token)
}

#[laravel::test]
async fn a_token_lets_the_cli_list_sources_until_it_is_revoked(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    Source::factory().create().await?;
    let token = token_for(&app, &user).await?;

    app.get("/api/v1/sources")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/api/v1/sources")
        .token("unm_wrong")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/api/v1/sources")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count(1);

    let saved = ApiToken::query().first().await?.expect("the token is saved");
    assert_ne!(saved.token_hash, token, "only a hash is stored");
    assert!(saved.last_used_at.is_some());

    app.delete(format!("/tokens/{}", saved.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/tokens");
    app.get("/api/v1/sources")
        .token(&token)
        .header("accept", "application/json")
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn teammates_cant_revoke_each_others_tokens(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let teammate = User::factory().create().await?;
    token_for(&app, &owner).await?;
    let saved = ApiToken::query().first().await?.expect("the token is saved");

    app.get("/tokens")
        .acting_as(&teammate)
        .await
        .assert_inertia()
        .has_count("tokens", 0);
    app.delete(format!("/tokens/{}", saved.id))
        .acting_as(&teammate)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_stream_needs_a_token_and_a_real_source(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token_for(&app, &user).await?;

    app.get("/api/v1/sources/1/stream")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get(format!("/api/v1/sources/{}/stream", SourceId::new()))
        .token(&token)
        .header("accept", "application/json")
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_stream_takes_the_released_clis_after_and_newer_clis_cursor(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory().create().await?;
    let token = token_for(&app, &user).await?;
    let stream = format!("/api/v1/sources/{}/stream", source.id);
    insert(&source, 1001).await?;
    let (sent, _) = Cursor::starting_at(snapshot("1000:1000:"))
        .next(source.id, snapshot("1002:1002:"))
        .await?;
    let cursor = sent[0].1.clone().expect("each webhook has a cursor");

    for query in [
        String::new(),
        format!("?after={}", WebhookId::new()),
        format!("?cursor={cursor}"),
    ] {
        let open = app.get(format!("{stream}{query}")).token(&token);
        assert!(
            tokio::time::timeout(Duration::from_millis(500), open).await.is_err(),
            "the stream opens for {query:?}"
        );
    }

    // Well formed, but with a snapshot Postgres would refuse, or from transactions it hasn't reached.
    let refused = URL_SAFE_NO_PAD.encode("1000:1000:/0:0:/1/00000000-0000-0000-0000-000000000000");
    let ahead = URL_SAFE_NO_PAD.encode(format!("{}:{}:", u64::MAX - 1, u64::MAX - 1));
    for cursor in ["nonsense", &refused, &ahead] {
        app.get(format!("{stream}?cursor={cursor}"))
            .token(&token)
            .header("accept", "application/json")
            .await
            .assert_invalid(&["cursor"]);
    }

    Ok(())
}

#[laravel::test]
async fn a_received_webhook_records_the_transaction_that_saved_it(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    let id = webhook.id;
    let recorded = laravel::db::query!(
        "SELECT txid = pg_current_xact_id() AND snapshot IS NOT NULL FROM webhooks WHERE id = {id}"
    )
    .scalar::<bool>()
    .await?;
    assert_eq!(
        recorded,
        Some(true),
        "a webhook with no transaction would never be streamed"
    );

    Ok(())
}

/// A snapshot as Postgres writes one: every transaction below `xmin` committed, none from `xmax`
/// on, and those between committed except the ones listed.
fn snapshot(text: &str) -> Snapshot {
    text.parse().expect("a valid snapshot")
}

/// Saves a webhook as if transaction `txid` inserted it once every earlier one had committed.
/// Whether it has committed yet is up to the snapshots the cursor is given.
async fn insert(source: &Source, txid: u64) -> laravel::Result<WebhookId> {
    insert_seeing(source, txid, &format!("{txid}:{txid}:")).await
}

/// Saves a webhook as if transaction `txid` inserted it when Postgres's snapshot was `seeing`.
async fn insert_seeing(source: &Source, txid: u64, seeing: &str) -> laravel::Result<WebhookId> {
    let id = WebhookId::new();
    let source_id = source.id;
    let txid = txid.to_string();
    let now = laravel::now().timestamp();
    laravel::db::query!(
        "INSERT INTO webhooks (id, source_id, method, headers, body, size, txid, snapshot, created_at, updated_at)
         VALUES ({id}, {source_id}, 'POST', '[]'::jsonb, ''::bytea, 0, {txid}::text::xid8, {seeing}::text::pg_snapshot, {now}, {now})"
    )
    .insert()
    .await?;

    Ok(id)
}

fn ids(sent: &[(Webhook, Option<String>)]) -> Vec<WebhookId> {
    sent.iter().map(|(webhook, _)| webhook.id).collect()
}

/// A new stream picking up from the event `id` the CLI got last.
fn resume(cursor: &Option<String>) -> Cursor {
    cursor
        .as_deref()
        .expect("each event has a cursor")
        .parse()
        .expect("a cursor this server gave out")
}

#[laravel::test]
async fn the_stream_sends_each_new_webhook_once_in_order(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let other = Source::factory().create().await?;
    let mut cursor = Cursor::starting_at(snapshot("1000:1000:"));

    let first = insert(&source, 1001).await?;
    insert(&other, 1002).await?;
    let second = insert(&source, 1003).await?;

    let (sent, more) = cursor.next(source.id, snapshot("1004:1004:")).await?;
    assert_eq!(ids(&sent), [first, second]);
    assert!(!more);
    assert!(
        cursor.next(source.id, snapshot("1004:1004:")).await?.0.is_empty(),
        "sent once"
    );

    Ok(())
}

#[laravel::test]
async fn streamed_webhooks_keep_every_header_and_binary_bodies(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let webhook = webhooks::receive(&source, "PUT", vec![("x-test".into(), "1".into())], vec![0, 159, 255]).await?;

    let streamed = serde_json::to_value(StreamedWebhook::new(webhook, Some("next".into())))?;
    assert_eq!(streamed["method"], "PUT");
    assert_eq!(streamed["headers"][0], serde_json::json!(["x-test", "1"]));
    assert_eq!(streamed["body"], "AJ//", "binary bodies survive as base64");
    assert_eq!(streamed["cursor"], "next");

    Ok(())
}

#[laravel::test]
async fn a_webhook_that_commits_after_a_later_one_is_still_streamed(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let mut cursor = Cursor::starting_at(snapshot("1000:1000:"));

    // 1001 inserted first, but 1002 committed while it was still open.
    let slow = insert(&source, 1001).await?;
    let fast = insert_seeing(&source, 1002, "1001:1002:1001").await?;
    let (sent, _) = cursor.next(source.id, snapshot("1001:1003:1001")).await?;
    assert_eq!(ids(&sent), [fast]);

    // However long it stays open, and however busy the source gets meanwhile.
    app.travel(10.minutes());
    let source_id = source.id;
    let now = laravel::now().timestamp();
    laravel::db::query!(
        "INSERT INTO webhooks (id, source_id, method, headers, body, size, txid, created_at, updated_at)
         SELECT gen_random_uuid(), {source_id}, 'POST', '[]'::jsonb, ''::bytea, 0, (1002 + n)::text::xid8,
                {now}, {now}
         FROM generate_series(1, 600) AS n"
    )
    .insert()
    .await?;
    let mut busy = 0;
    loop {
        let (sent, more) = cursor.next(source.id, snapshot("1001:1700:1001")).await?;
        assert!(!ids(&sent).contains(&slow));
        busy += sent.len();
        if !more {
            break;
        }
    }
    assert_eq!(busy, 600);

    let (sent, _) = cursor.next(source.id, snapshot("1700:1700:")).await?;
    assert_eq!(ids(&sent), [slow]);
    assert!(
        cursor.next(source.id, snapshot("1700:1700:")).await?.0.is_empty(),
        "sent once"
    );

    Ok(())
}

#[laravel::test]
async fn reconnecting_with_the_cursor_never_sends_webhooks_from_before_listening(
    _app: Application,
) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let before = insert(&source, 1001).await?;
    let open_at_start = insert(&source, 1002).await?;
    // Listening began after 1001 committed, while 1002 was still open.
    let mut cursor = Cursor::starting_at(snapshot("1002:1003:1002"));
    let ready = cursor.started_id();

    let a = insert_seeing(&source, 1003, "1002:1003:1002").await?;
    let b = insert_seeing(&source, 1004, "1002:1004:1002").await?;
    let (sent, _) = cursor.next(source.id, snapshot("1005:1005:")).await?;
    assert_eq!(ids(&sent), [open_at_start, a, b]);

    // The CLI got the first, then lost the connection.
    let mut resumed = resume(&sent[0].1);
    let c = insert(&source, 1005).await?;
    let mut again = Vec::new();
    for _ in 0..3 {
        again.extend(ids(&resumed.next(source.id, snapshot("1006:1006:")).await?.0));
    }
    assert_eq!(again, [a, b, c]);

    // Or it lost it before any webhook arrived, and only has the ID `ready` named. One still open
    // when listening began counts as from before then.
    let mut resumed = Cursor::resume_after(source.id, ready, snapshot("1006:1006:")).await?;
    assert_eq!(ids(&all(&mut resumed, &source, "1006:1006:").await?), [a, b, c]);

    // Nor does the released CLI's `?after=`, from the highest webhook it got. One that was still
    // open when `b` was inserted comes again, and it skips the ones it has.
    let mut resumed = Cursor::resume_after(source.id, b, snapshot("1006:1006:")).await?;
    let sent = all(&mut resumed, &source, "1006:1006:").await?;
    assert_eq!(ids(&sent), [open_at_start, c]);
    assert!(!ids(&sent).contains(&before));

    Ok(())
}

#[laravel::test]
async fn the_released_cli_never_gets_one_that_committed_before_listening_began(
    _app: Application,
) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    // 1002 committed before listening began, while some unrelated transaction, 1001, stayed open.
    let before = insert_seeing(&source, 1002, "1001:1002:1001").await?;
    let mut cursor = Cursor::starting_at(snapshot("1001:1003:1001"));
    let had = insert_seeing(&source, 1003, "1001:1003:1001").await?;
    let (sent, _) = cursor.next(source.id, snapshot("1004:1004:")).await?;
    assert_eq!(ids(&sent), [had]);

    let mut resumed = Cursor::resume_after(source.id, had, snapshot("1004:1004:")).await?;
    let sent = all(&mut resumed, &source, "1004:1004:").await?;
    assert!(!ids(&sent).contains(&before));

    Ok(())
}

/// Everything the cursor has to send as of `now`.
async fn all(cursor: &mut Cursor, source: &Source, now: &str) -> laravel::Result<Vec<(Webhook, Option<String>)>> {
    let mut sent = Vec::new();
    loop {
        let (batch, more) = cursor.next(source.id, snapshot(now)).await?;
        sent.extend(batch);
        if !more {
            return Ok(sent);
        }
    }
}

#[laravel::test]
async fn a_backlog_goes_out_in_batches_and_resumes_mid_batch(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let mut cursor = Cursor::starting_at(snapshot("1000:1000:"));
    let mut backlog = Vec::new();
    for txid in 1001..1013 {
        backlog.push(insert(&source, txid).await?);
    }

    let (first, more) = cursor.next(source.id, snapshot("1013:1013:")).await?;
    assert_eq!(ids(&first), backlog[..10]);
    assert!(more);

    // One that commits during the backlog waits for the next round.
    let later = insert(&source, 1013).await?;
    let mut resumed = resume(&first[4].1);
    let mut rest = Vec::new();
    for _ in 0..3 {
        rest.extend(ids(&resumed.next(source.id, snapshot("1014:1014:")).await?.0));
    }
    assert_eq!(rest[..7], backlog[5..]);
    assert_eq!(rest[7..], [later]);

    Ok(())
}

#[laravel::test]
async fn the_released_cli_resuming_from_ready_gets_nothing_older(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    insert(&source, 1001).await?;
    // An ID made a moment before the stream started, for a webhook it still sends.
    let earlier = WebhookId::new();
    let ready = Cursor::starting_at(snapshot("1002:1002:")).started_id();
    assert!(ready.to_string().starts_with("wh_"));
    assert!(earlier > ready, "the CLI moves on from it once it sees a webhook");

    let after = insert(&source, 1002).await?;
    assert!(after > ready);

    let mut resumed = Cursor::resume_after(source.id, ready, snapshot("1003:1003:")).await?;
    let (sent, _) = resumed.next(source.id, snapshot("1003:1003:")).await?;
    assert_eq!(ids(&sent), [after]);

    Ok(())
}

#[laravel::test]
async fn the_released_cli_resuming_after_a_webhook_gets_only_ones_it_may_have_missed(
    app: Application,
) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let old = insert(&source, 1001).await?;
    app.travel(5.minutes());
    let before = insert(&source, 1002).await?;
    let slow = insert(&source, 1003).await?;
    // Inserted while `slow` was open; the old stream sent it, then dropped before `slow` committed.
    let had = insert_seeing(&source, 1004, "1003:1004:1003").await?;

    let mut resumed = Cursor::resume_after(source.id, had, snapshot("1005:1005:")).await?;
    let sent = all(&mut resumed, &source, "1005:1005:").await?;
    assert_eq!(ids(&sent), [slow]);
    assert!(!ids(&sent).contains(&old) && !ids(&sent).contains(&before));
    assert!(
        sent.iter().all(|(_, cursor)| cursor.is_none()),
        "the CLI skips these by ID, so they carry no cursor"
    );

    let new = insert(&source, 1005).await?;
    let (sent, _) = resumed.next(source.id, snapshot("1006:1006:")).await?;
    assert_eq!(ids(&sent), [new]);
    assert!(sent[0].1.is_some());

    Ok(())
}

#[laravel::test]
async fn the_released_cli_back_from_a_long_sleep_gets_every_webhook_after_its_last(
    app: Application,
) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let had = insert(&source, 1001).await?;
    app.travel(30.minutes());
    let first = insert(&source, 1002).await?;
    app.travel(30.minutes());
    let second = insert(&source, 1003).await?;
    app.travel(5.minutes());

    let mut resumed = Cursor::resume_after(source.id, had, snapshot("1004:1004:")).await?;
    assert_eq!(ids(&all(&mut resumed, &source, "1004:1004:").await?), [first, second]);

    // The start of everything sends all the source still has.
    let start = WebhookId::from_uuid(Uuid::nil());
    let mut resumed = Cursor::resume_after(source.id, start, snapshot("1004:1004:")).await?;
    assert_eq!(
        ids(&all(&mut resumed, &source, "1004:1004:").await?),
        [had, first, second]
    );

    Ok(())
}
