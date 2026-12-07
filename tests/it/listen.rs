use app::actions::webhooks;
use app::http::handlers::api::sources::stream::{Cursor, StreamedWebhook, received_after};
use app::models::{ApiToken, Source, User, WebhookId};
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

    app.get("/api/sources")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/api/sources")
        .token("unm_wrong")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/api/sources")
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
    app.get("/api/sources")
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

    app.get("/api/sources/1/stream")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
    app.get("/api/sources/999/stream")
        .token(&token)
        .header("accept", "application/json")
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_stream_reads_each_new_webhook_once_in_order(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let other = Source::factory().create().await?;
    let first = webhooks::receive(
        &source,
        "POST",
        vec![("x-test".into(), "1".into())],
        b"{\"n\":1}".to_vec(),
    )
    .await?;
    webhooks::receive(&other, "POST", vec![], b"{}".to_vec()).await?;
    let second = webhooks::receive(&source, "PUT", vec![], vec![0, 159, 255]).await?;

    let ids: Vec<WebhookId> = received_after(source.id, start(), 10)
        .await?
        .iter()
        .map(|w| w.id)
        .collect();
    assert_eq!(ids, [first.id, second.id]);
    assert!(received_after(source.id, second.id, 10).await?.is_empty());

    let streamed = serde_json::to_value(StreamedWebhook::from(
        received_after(source.id, first.id, 10).await?.remove(0),
    ))?;
    assert_eq!(streamed["method"], "PUT");
    assert_eq!(streamed["body"], "AJ//", "binary bodies survive as base64");

    let streamed = serde_json::to_value(StreamedWebhook::from(
        received_after(source.id, start(), 10).await?.remove(0),
    ))?;
    assert_eq!(streamed["headers"][0], serde_json::json!(["x-test", "1"]));

    Ok(())
}

/// Before every webhook, where a new stream on an empty source starts.
fn start() -> WebhookId {
    WebhookId::from_uuid(Uuid::nil())
}

/// An ID made now, for a webhook whose insert hasn't committed yet.
async fn reserve_an_id() -> laravel::Result<WebhookId> {
    Ok(WebhookId::new())
}

/// Commits a webhook with an ID that was made earlier, like a slow insert finishing.
async fn commit_late(source: &Source, id: WebhookId) -> laravel::Result<()> {
    let source_id = source.id;
    let now = laravel::now().timestamp();
    laravel::db::query!(
        "INSERT INTO webhooks (id, source_id, method, headers, body, size, created_at, updated_at)
         VALUES ({id}, {source_id}, 'POST', '[]'::jsonb, ''::bytea, 0, {now}, {now})"
    )
    .insert()
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_webhook_that_commits_after_a_later_one_is_still_streamed(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let mut cursor = Cursor::new(start());

    let slow = reserve_an_id().await?;
    let fast = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let (sent, _) = cursor.next(source.id).await?;
    assert_eq!(sent.iter().map(|w| w.id).collect::<Vec<_>>(), [fast.id]);

    commit_late(&source, slow).await?;
    let (sent, more) = cursor.next(source.id).await?;
    assert_eq!(sent.iter().map(|w| w.id).collect::<Vec<_>>(), [slow]);
    assert!(!more);
    assert!(cursor.next(source.id).await?.0.is_empty(), "sent once");

    // Ids are only watched for 30 seconds and 30 polls, so an abandoned one isn't polled forever.
    let abandoned = reserve_an_id().await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    cursor.next(source.id).await?;
    app.travel(31.seconds());
    for _ in 0..30 {
        cursor.next(source.id).await?;
    }
    commit_late(&source, abandoned).await?;
    assert!(cursor.next(source.id).await?.0.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_stream_held_up_sending_still_watches_its_gaps(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let mut cursor = Cursor::new(start());

    let slow = reserve_an_id().await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    cursor.next(source.id).await?;

    // Sending to a slow laptop took a minute, and the stream hasn't polled since.
    app.travel(60.seconds());
    commit_late(&source, slow).await?;
    let (sent, _) = cursor.next(source.id).await?;
    assert_eq!(sent.iter().map(|w| w.id).collect::<Vec<_>>(), [slow]);

    Ok(())
}

#[laravel::test]
async fn a_resumed_stream_sends_recent_webhooks_again(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let old = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    app.travel(1.minutes());
    let slow = reserve_an_id().await?;
    let seen = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    // The old stream sent `seen`, then dropped; `slow` committed before the CLI reconnected.
    commit_late(&source, slow).await?;

    let mut cursor = Cursor::resume(seen.id);
    let (sent, _) = cursor.next(source.id).await?;
    let ids: Vec<WebhookId> = sent.iter().map(|w| w.id).collect();
    assert_eq!(ids, [slow, seen.id], "the CLI skips the ones it already has");
    assert!(!ids.contains(&old.id), "only the last few seconds");

    let new = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let mut sent = Vec::new();
    for _ in 0..3 {
        sent.extend(cursor.next(source.id).await?.0.into_iter().map(|w| w.id));
    }
    assert_eq!(sent, [new.id]);

    Ok(())
}

#[laravel::test]
async fn late_webhooks_share_the_batch_limit(_app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let other = Source::factory().create().await?;
    let mut cursor = Cursor::new(start());

    let mut slow = Vec::new();
    for _ in 0..12 {
        slow.push(reserve_an_id().await?);
        webhooks::receive(&other, "POST", vec![], b"{}".to_vec()).await?;
    }
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    cursor.next(source.id).await?;
    for id in &slow {
        commit_late(&source, *id).await?;
    }

    let (first, more) = cursor.next(source.id).await?;
    assert_eq!(first.len(), 10);
    assert!(more);
    let (rest, _) = cursor.next(source.id).await?;
    assert_eq!(rest.len(), 2, "the ones left over aren't lost");

    Ok(())
}
