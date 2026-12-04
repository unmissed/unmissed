use app::actions::webhooks;
use app::http::handlers::api::sources::stream::{StreamedWebhook, received_after};
use app::models::{ApiToken, Source, User};
use laravel::testing::prelude::*;

async fn token_for(app: &Application, user: &User) -> laravel::Result<String> {
    let page = app
        .post("/tokens")
        .acting_as(user)
        .form([("name", "My laptop")])
        .follow_redirects()
        .await
        .assert_inertia();

    let token = serde_json::to_value(page.page())?["flash"]["token"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(token.starts_with("unm_"), "the new token is shown once");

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

    let ids: Vec<i64> = received_after(source.id, 0).await?.iter().map(|w| w.id).collect();
    assert_eq!(ids, [first.id, second.id]);
    assert!(received_after(source.id, second.id).await?.is_empty());

    let streamed = serde_json::to_value(StreamedWebhook::from(
        received_after(source.id, first.id).await?.remove(0),
    ))?;
    assert_eq!(streamed["method"], "PUT");
    assert_eq!(streamed["body"], "AJ//", "binary bodies survive as base64");

    let streamed = serde_json::to_value(StreamedWebhook::from(received_after(source.id, 0).await?.remove(0)))?;
    assert_eq!(streamed["headers"][0], serde_json::json!(["x-test", "1"]));

    Ok(())
}
