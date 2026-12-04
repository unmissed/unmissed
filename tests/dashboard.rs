use app::actions::webhooks;
use app::models::{Delivery, Source, User, Webhook};
use laravel::testing::prelude::*;

#[laravel::test]
async fn sources_can_be_created_with_a_receiving_url(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&user)
        .form([("name", "Stripe"), ("forward_url", "https://app.test/stripe")])
        .await
        .assert_redirect();

    let source = Source::first_where(Source::name.eq("Stripe")).await?.unwrap();
    assert_eq!(source.token.len(), 32);

    app.get("/sources")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Sources/Index")
        .first("sources", |item| {
            item.equals("name", "Stripe")
                .satisfies("receiving_url", |url: String| {
                    url.ends_with(&format!("/in/{}", source.token))
                })
                .etc()
        });

    Ok(())
}

#[laravel::test]
async fn a_forward_url_must_be_http(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&user)
        .form([("name", "Stripe"), ("forward_url", "not a url")])
        .await
        .assert_invalid(&["forward_url"]);

    app.assert_database_empty("sources").await;

    Ok(())
}

#[laravel::test]
async fn sources_can_be_edited_and_deleted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory().create().await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([("name", "Renamed"), ("forward_url", "https://app.test/new")])
        .await
        .assert_redirect();
    app.assert_database_has(
        "sources",
        json!({ "id": source.id, "name": "Renamed", "token": source.token }),
    )
    .await;

    app.delete(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.assert_database_empty("sources").await;
    app.assert_database_empty("webhooks").await;

    Ok(())
}

#[laravel::test]
async fn a_source_lists_its_webhooks_with_their_status(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory().create().await?;
    let other = Source::factory().create().await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    webhooks::receive(&other, "POST", vec![], b"{}".to_vec()).await?;

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Sources/Show")
        .has_count("events", 1)
        .first("events", |event| {
            event
                .equals("id", webhook.id)
                .equals("status", "pending")
                .equals("size", 2)
                .etc()
        });

    Ok(())
}

#[laravel::test]
async fn a_webhook_shows_its_headers_body_and_attempts(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory().create().await?;
    let webhook = webhooks::receive(
        &source,
        "POST",
        vec![("content-type".into(), "application/json".into())],
        br#"{"ok":true}"#.to_vec(),
    )
    .await?;

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Webhooks/Show")
        .equals("body", r#"{"ok":true}"#)
        .has_count("headers", 1)
        .has_count("deliveries", 1)
        .missing("webhook.body");

    Ok(())
}

#[laravel::test]
async fn the_resend_button_queues_the_webhook_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory().create().await?;
    let webhook: Webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let mut delivery = Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
        .await?
        .unwrap();
    laravel::model::update!(delivery {
        status: app::models::DeliveryStatus::Failed
    })
    .await?;

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 2).await;
    app.assert_database_has("deliveries", json!({ "webhook_id": webhook.id, "status": "pending" }))
        .await;

    Ok(())
}
