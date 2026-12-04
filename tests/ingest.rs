use app::models::{Delivery, DeliveryStatus, Source, Webhook};
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_webhook_is_stored_exactly_as_sent(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let body = r#"{"type":"invoice.paid",  "amount": 4200}"#;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .header("stripe-signature", "t=1,v1=abc")
        .body(body)
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.body, body.as_bytes());
    assert_eq!(webhook.method, "POST");
    assert_eq!(webhook.content_type.as_deref(), Some("application/json"));
    assert_eq!(webhook.size, body.len() as i64);
    assert!(
        webhook
            .header_pairs()
            .contains(&("stripe-signature".into(), "t=1,v1=abc".into()))
    );

    let delivery = Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
        .await?
        .unwrap();
    assert_eq!(delivery.status, DeliveryStatus::Pending);

    Ok(())
}

#[laravel::test]
async fn put_and_patch_webhooks_are_accepted(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let url = format!("/in/{}", source.token);

    app.put(&url).body("a=1").await.assert_ok();
    app.patch(&url).body("a=2").await.assert_ok();

    app.assert_database_count("webhooks", 2).await;

    Ok(())
}

#[laravel::test]
async fn an_unknown_token_is_not_found(app: Application) {
    app.post("/in/not-a-real-token").body("{}").await.assert_not_found();

    app.assert_database_empty("webhooks").await;
}

#[laravel::test]
async fn the_receiving_url_needs_no_session_or_csrf_token(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("event=ping")
        .await
        .assert_ok();

    Ok(())
}
