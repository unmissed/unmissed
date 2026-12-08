use app::actions::{deliveries, webhooks};
use app::models::{Delivery, DeliveryAttempt, DeliveryStatus, DestinationId, Source, Webhook};
use laravel::http::Method;
use laravel::http::client;
use laravel::testing::prelude::*;

async fn receive(source: &Source) -> laravel::Result<Webhook> {
    webhooks::receive(
        source,
        "POST",
        vec![
            ("content-type".into(), "application/json".into()),
            ("stripe-signature".into(), "t=1,v1=abc".into()),
            ("host".into(), "unmissed.test".into()),
            ("connection".into(), "keep-alive, X-Proxy-Hop".into()),
            ("x-proxy-hop".into(), "edge-1".into()),
            (
                "traceparent".into(),
                "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01".into(),
            ),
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
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = receive(&source).await?;

    deliveries::work(10, 1).await?;

    http.assert_sent(|request| {
        request.method() == Method::POST
            && request.url() == "https://app.test/webhooks"
            && request.body() == br#"{"type":"invoice.paid"}"#
            && request.has_header("content-type", "application/json")
            && request.has_header("stripe-signature", "t=1,v1=abc")
            && request.has_header("traceparent", "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
            && request.has_header("x-unmissed-webhook-id", &webhook.id.to_string())
            && request.has_header("x-unmissed-attempt", "1")
            && request.header("host") != Some("unmissed.test")
            && request.header("x-proxy-hop").is_none()
    });

    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(delivery.attempts_count, 1);
    assert!(delivery.delivered_at.is_some());

    app.assert_database_has(
        "delivery_attempts",
        json!({ "delivery_id": delivery.id.uuid(), "number": 1, "status_code": 200 }),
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
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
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
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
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
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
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
async fn a_worker_whose_lease_was_taken_leaves_the_delivery_to_the_new_one(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = receive(&source).await?;

    let slow = deliveries::claim(10).await?.remove(0);
    app.travel(61.seconds());
    let current = deliveries::claim(10).await?.remove(0);

    // The slow worker gets to it while the other worker has it out.
    deliveries::deliver(slow).await?;
    http.assert_nothing_sent();
    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Pending);
    assert_eq!(delivery.attempts_count, 0);
    assert_eq!(delivery.locked_until, current.locked_until);
    app.assert_database_missing("delivery_attempts", json!({ "delivery_id": delivery.id.uuid() }))
        .await;

    deliveries::deliver(current).await?;
    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(delivery.attempts_count, 1);
    app.assert_database_count("delivery_attempts", 1).await;
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn a_worker_whose_lease_was_taken_cant_undo_a_finished_send(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = receive(&source).await?;

    let slow = deliveries::claim(10).await?.remove(0);
    app.travel(61.seconds());
    assert_eq!(deliveries::work(10, 1).await?, 1);

    deliveries::deliver(slow).await?;

    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(delivery.attempts_count, 1);
    assert_eq!(delivery.last_status_code, Some(200));
    app.assert_database_count("delivery_attempts", 1).await;
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test]
async fn a_send_that_fails_to_record_leaves_no_attempt_behind(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("write-fails.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://write-fails.test/webhooks")
        .create()
        .await?;
    let webhook = receive(&source).await?;
    // Fails the delivery's update after its attempt is written, for this destination only.
    laravel::db::query!(
        "CREATE OR REPLACE FUNCTION fail_delivery_update() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF EXISTS (SELECT 1 FROM destinations WHERE id = NEW.destination_id AND url LIKE 'https://write-fails.test/%') THEN
                 RAISE EXCEPTION 'the delivery failed to update';
             END IF;
             RETURN NEW;
         END $$;
         CREATE OR REPLACE TRIGGER fail_delivery_update BEFORE UPDATE ON deliveries FOR EACH ROW
             WHEN (NEW.attempts_count <> OLD.attempts_count) EXECUTE FUNCTION fail_delivery_update();"
    )
    .unprepared()
    .await?;

    let claimed = deliveries::claim(10).await?.remove(0);
    assert!(deliveries::deliver(claimed).await.is_err());
    app.assert_database_count("delivery_attempts", 0).await;

    laravel::db::query!("DROP TRIGGER fail_delivery_update ON deliveries; DROP FUNCTION fail_delivery_update();")
        .unprepared()
        .await?;
    app.travel(61.seconds());
    assert_eq!(deliveries::work(10, 1).await?, 1);

    let delivery = delivery_for(&webhook).await?;
    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert_eq!(delivery.attempts_count, 1);
    app.assert_database_has(
        "delivery_attempts",
        json!({ "delivery_id": delivery.id.uuid(), "number": 1 }),
    )
    .await;
    app.assert_database_count("delivery_attempts", 1).await;
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn a_delivered_webhook_can_be_sent_again(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = receive(&source).await?;
    deliveries::work(10, 1).await?;

    webhooks::resend(&webhook, &destination_ids(&source).await?).await?;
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
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = receive(&source).await?;
    deliveries::work(10, 1).await?;

    webhooks::resend(&webhook, &destination_ids(&source).await?).await?;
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
async fn the_current_destination_url_is_used(_app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let source = Source::factory()
        .forwarding_to("https://old.test/hook")
        .create()
        .await?;
    receive(&source).await?;

    let mut destination = source.destinations().await?.remove(0);
    laravel::model::update!(destination {
        url: "https://new.test/hook"
    })
    .await?;
    deliveries::work(10, 1).await?;

    http.assert_sent(|request| request.url() == "https://new.test/hook");

    Ok(())
}

#[laravel::test]
async fn each_destination_gets_its_own_delivery_and_retries(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200).with("analytics.test/*", 503);
    let source = Source::factory()
        .forwarding_to("https://app.test/hook")
        .create()
        .await?;
    source.add_destination("https://analytics.test/hook").await?;
    let webhook = receive(&source).await?;

    deliveries::work(10, 2).await?;

    let deliveries = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::id)
        .get()
        .await?;
    assert_eq!(deliveries.len(), 2);
    assert_eq!(deliveries[0].status, DeliveryStatus::Delivered);
    assert_eq!(deliveries[1].status, DeliveryStatus::Retrying);
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn deliveries_are_claimed_oldest_due_first(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let first = receive(&source).await?;
    let second = receive(&source).await?;
    let third = receive(&source).await?;
    let (first, second, third) = (
        delivery_for(&first).await?,
        delivery_for(&second).await?,
        delivery_for(&third).await?,
    );
    // The newest one has been due the longest, so it goes first; equal times go by id.
    let earlier = laravel::now().timestamp().minus(1.minutes());
    laravel::db::query!("UPDATE deliveries SET next_attempt_at = {earlier} WHERE id = {third.id}")
        .statement()
        .await?;
    app.travel(1.seconds());

    let claimed: Vec<_> = deliveries::claim(10)
        .await?
        .iter()
        .map(|delivery| delivery.id)
        .collect();
    assert_eq!(claimed, vec![third.id, first.id, second.id]);

    Ok(())
}

async fn destination_ids(source: &Source) -> laravel::Result<Vec<DestinationId>> {
    Ok(source
        .connections()
        .await?
        .iter()
        .map(|connection| connection.destination_id)
        .collect())
}
