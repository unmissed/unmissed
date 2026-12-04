use app::actions::{deliveries, webhooks};
use app::models::{Delivery, DeliveryAttempt, DeliveryStatus, Source, Webhook};
use laravel::http::Method;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn receive(source: &Source) -> laravel::Result<Webhook> {
    webhooks::receive(
        source,
        "POST",
        vec![
            ("content-type".into(), "application/json".into()),
            ("stripe-signature".into(), "t=1,v1=abc".into()),
            ("host".into(), "unmissed.test".into()),
        ],
        br#"{"type":"invoice.paid"}"#.to_vec(),
    )
    .await
}

async fn delivery_for(webhook: &Webhook) -> laravel::Result<Delivery> {
    Ok(Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::id.desc())
        .first()
        .await?
        .unwrap())
}

#[laravel::test]
async fn a_webhook_is_forwarded_with_its_body_and_headers(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = create!(Source::factory() { forward_url: "https://app.test/webhooks" }).await?;
    let webhook = receive(&source).await?;

    deliveries::work(10, 1).await?;

    http.assert_sent(|request| {
        request.method() == Method::POST
            && request.url() == "https://app.test/webhooks"
            && request.body() == br#"{"type":"invoice.paid"}"#
            && request.has_header("content-type", "application/json")
            && request.has_header("stripe-signature", "t=1,v1=abc")
            && request.has_header("x-unmissed-webhook-id", &webhook.id.to_string())
            && request.has_header("x-unmissed-attempt", "1")
            && request.header("host") != Some("unmissed.test")
    });

    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(delivery.attempts_count, 1);
    assert!(delivery.delivered_at.is_some());

    app.assert_database_has(
        "delivery_attempts",
        json!({ "delivery_id": delivery.id, "number": 1, "status_code": 200 }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn a_webhook_waits_until_the_app_is_back(app: Application) -> laravel::Result<()> {
    let http = client::fake().with(
        "app.test/*",
        client::sequence().push(client::failed_connection()).push(503).push(200),
    );
    let source = create!(Source::factory() { forward_url: "https://app.test/webhooks" }).await?;
    let webhook = receive(&source).await?;

    deliveries::work(10, 1).await?;
    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Retrying);
    assert!(delivery.last_error.is_some());

    assert_eq!(deliveries::work(10, 1).await?, 0, "a retry waits for its backoff");

    app.travel(15.seconds());
    deliveries::work(10, 1).await?;
    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Retrying);
    assert_eq!(delivery.last_status_code, Some(503));

    app.travel(1.minutes());
    deliveries::work(10, 1).await?;
    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(delivery.attempts_count, 3);

    http.assert_sent_count(3);
    http.assert_sent(|request| request.has_header("x-unmissed-attempt", "3"));

    Ok(())
}

#[laravel::test]
async fn a_webhook_fails_after_three_days_of_retries(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 500);
    let source = create!(Source::factory() { forward_url: "https://app.test/webhooks" }).await?;
    let webhook = receive(&source).await?;

    for _ in 0..40 {
        deliveries::work(10, 1).await?;

        let delivery = delivery_for(&webhook).await?;
        if delivery.status == DeliveryStatus::Failed {
            break;
        }

        app.travel_to(delivery.next_attempt_at);
    }

    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Failed);
    assert!(delivery.attempts_count > 10);
    assert!(delivery.next_attempt_at > delivery.created_at.plus(72.hours()));

    let attempts = DeliveryAttempt::query()
        .filter(DeliveryAttempt::delivery_id.eq(delivery.id))
        .count()
        .await?;
    assert_eq!(attempts, delivery.attempts_count as u64);

    Ok(())
}

#[laravel::test]
async fn a_webhook_held_by_a_killed_worker_is_sent_after_its_lease(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = create!(Source::factory() { forward_url: "https://app.test/webhooks" }).await?;
    let webhook = receive(&source).await?;

    let claimed = deliveries::claim(10).await?;
    assert_eq!(claimed.len(), 1);

    assert_eq!(
        deliveries::work(10, 1).await?,
        0,
        "another worker must not take a held webhook"
    );
    http.assert_nothing_sent();

    app.travel(61.seconds());
    assert_eq!(deliveries::work(10, 1).await?, 1);

    assert_eq!(delivery_for(&webhook).await?.status, DeliveryStatus::Delivered);
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn a_delivered_webhook_can_be_sent_again(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = create!(Source::factory() { forward_url: "https://app.test/webhooks" }).await?;
    let webhook = receive(&source).await?;
    deliveries::work(10, 1).await?;

    webhooks::resend(&webhook).await?;
    deliveries::work(10, 1).await?;

    let count = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .count()
        .await?;
    assert_eq!(count, 2);
    assert_eq!(delivery_for(&webhook).await?.status, DeliveryStatus::Delivered);
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn resending_a_retrying_webhook_sends_it_now(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", client::sequence().push(500).push(200));
    let source = create!(Source::factory() { forward_url: "https://app.test/webhooks" }).await?;
    let webhook = receive(&source).await?;
    deliveries::work(10, 1).await?;

    webhooks::resend(&webhook).await?;
    deliveries::work(10, 1).await?;

    let count = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .count()
        .await?;
    assert_eq!(count, 1);
    assert_eq!(delivery_for(&webhook).await?.status, DeliveryStatus::Delivered);
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn the_current_forward_url_is_used(_app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let mut source = create!(Source::factory() { forward_url: "https://old.test/hook" }).await?;
    receive(&source).await?;

    laravel::model::update!(source {
        forward_url: "https://new.test/hook"
    })
    .await?;
    deliveries::work(10, 1).await?;

    http.assert_sent(|request| request.url() == "https://new.test/hook");

    Ok(())
}
