use app::actions::{deliveries, webhooks};
use app::models::{Alert, AlertKind, Delivery, DeliveryStatus, Source, User};
use laravel::db;
use laravel::http::client;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use app::actions::alerts::AlertMessage;

async fn alert_to_both() -> laravel::Result<()> {
    create!(Alert {
        kind: AlertKind::Email,
        target: "ops@example.com"
    })
    .await?;
    create!(Alert {
        kind: AlertKind::Webhook,
        target: "https://alerts.test/hook"
    })
    .await?;

    Ok(())
}

async fn retry(app: &Application, times: usize) -> laravel::Result<()> {
    for _ in 0..times {
        app.travel(30.minutes());
        deliveries::work(10, 1).await?;
    }

    Ok(())
}

#[laravel::test]
async fn an_app_that_keeps_failing_alerts_once_then_again_when_back(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake()
        .with(
            "app.test/*",
            client::sequence()
                .push(503)
                .push(503)
                .push(503)
                .push(503)
                .push(503)
                .push(200),
        )
        .with("alerts.test/*", 200);
    alert_to_both().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    deliveries::work(10, 1).await?;
    retry(&app, 1).await?;
    mail.assert_nothing_sent();

    retry(&app, 1).await?;
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.has_to("ops@example.com")
            && sent.mailable().event == "destination.down"
            && sent.text().is_some_and(|text| text.contains("503"))
    });
    http.assert_sent(|request| {
        request.url() == "https://alerts.test/hook"
            && serde_json::from_slice::<serde_json::Value>(request.body())
                .is_ok_and(|body| body["event"] == "destination.down" && body["text"].is_string())
    });

    retry(&app, 2).await?;
    mail.assert_sent_times::<AlertMessage>(1);

    retry(&app, 1).await?;
    mail.assert_sent_times::<AlertMessage>(2);
    mail.assert_sent_where::<AlertMessage>(|sent| sent.mailable().event == "destination.recovered");

    Ok(())
}

#[laravel::test]
async fn a_broken_alert_never_stops_deliveries(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let _http = client::fake()
        .with("app.test/*", 503)
        .with("alerts.test/*", client::failed_connection());
    alert_to_both().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    deliveries::work(10, 1).await?;
    retry(&app, 3).await?;

    app.assert_database_has("delivery_attempts", json!({ "number": 4 }))
        .await;

    Ok(())
}

#[laravel::test]
async fn alerts_are_added_tested_and_removed(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/alerts")
        .acting_as(&user)
        .form([("kind", "email"), ("target", "not an email")])
        .await
        .assert_invalid(&["target"]);
    app.post("/alerts")
        .acting_as(&user)
        .form([("kind", "webhook"), ("target", "ftp://example.com")])
        .await
        .assert_invalid(&["target"]);

    app.post("/alerts")
        .acting_as(&user)
        .form([("kind", "email"), ("target", " ops@example.com ")])
        .await
        .assert_redirect_to("/alerts");
    let alert = Alert::query().first_or_fail().await?;
    assert_eq!(alert.target, "ops@example.com");

    app.get("/alerts")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Alerts/Index")
        .has_count("alerts", 1);

    app.post(format!("/alerts/{}/pings", alert.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/alerts");
    mail.assert_sent_where::<AlertMessage>(|sent| sent.has_to("ops@example.com") && sent.mailable().event == "test");

    app.delete(format!("/alerts/{}", alert.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/alerts");
    app.assert_database_count("alerts", 0).await;

    Ok(())
}

#[laravel::test]
async fn one_refused_payload_does_not_count_as_the_app_being_down(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _http = client::fake().with(
        "app.test/*",
        client::sequence().push(422).push(200).push(422).push(422).push(422),
    );
    alert_to_both().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"bad".to_vec()).await?;
    webhooks::receive(&source, "POST", vec![], b"good".to_vec()).await?;

    deliveries::work(10, 1).await?;
    retry(&app, 3).await?;

    app.assert_database_has("delivery_attempts", json!({ "number": 4 }))
        .await;
    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn a_success_still_counts_after_retention_deletes_it(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _http = client::fake().with(
        "app.test/*",
        client::sequence().push(422).push(200).push(422).push(422).push(422),
    );
    alert_to_both().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"bad".to_vec()).await?;
    let good = webhooks::receive(&source, "POST", vec![], b"good".to_vec()).await?;
    deliveries::work(10, 1).await?;

    // Retention deletes the delivered webhook, and its delivery with it.
    good.delete().await?;
    retry(&app, 3).await?;

    app.assert_database_has("delivery_attempts", json!({ "number": 4 }))
        .await;
    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn webhooks_held_for_a_down_app_go_as_soon_as_it_is_back(app: Application) -> laravel::Result<()> {
    let mut responses = client::sequence();
    for _ in 0..9 {
        responses = responses.push(503);
    }
    let http = client::fake().with("app.test/*", responses.push(200).push(200).push(200));
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    for _ in 0..3 {
        webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    }
    deliveries::work(10, 1).await?;
    retry(&app, 2).await?;

    // Two of them back off for hours, as they would after a long outage.
    let held: Vec<Delivery> = Delivery::query().order_by(Delivery::id).get().await?;
    let later = laravel::now().timestamp().plus(8.hours());
    for delivery in &held[1..] {
        db::query!("UPDATE deliveries SET next_attempt_at = {later} WHERE id = {delivery.id}")
            .statement()
            .await?;
    }

    retry(&app, 1).await?;
    deliveries::work(10, 1).await?;

    let delivered = Delivery::query()
        .filter(Delivery::status.eq(DeliveryStatus::Delivered))
        .count()
        .await?;
    assert_eq!(delivered, 3);
    http.assert_sent_count(12);

    Ok(())
}

#[laravel::test]
async fn a_try_that_failed_while_the_app_came_back_goes_again_shortly(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 503);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;
    retry(&app, 3).await?;

    // Another worker's success brought the app back while this try was still in flight.
    app.travel(30.minutes());
    let now = laravel::now().timestamp();
    db::query!("UPDATE destinations SET recovered_at = {now}")
        .statement()
        .await?;
    deliveries::work(10, 1).await?;

    let delivery = Delivery::query().first().await?.unwrap();
    assert_eq!(delivery.attempts_count, 5);
    assert_eq!(delivery.next_attempt_at, laravel::now().timestamp().plus(10.seconds()));

    Ok(())
}
