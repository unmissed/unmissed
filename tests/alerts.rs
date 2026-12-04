use app::actions::{deliveries, webhooks};
use app::models::{Alert, AlertKind, Delivery, DeliveryStatus, Source, User};
use laravel::db;
use laravel::http::client;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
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

/// An app that went down a while ago, with two webhooks waiting for it.
async fn app_down_since(since: Timestamp) -> laravel::Result<Source> {
    let source = Source::factory()
        .forwarding_to("https://app.test/secret-path?token=abc")
        .create()
        .await?;
    for _ in 0..2 {
        webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    }
    db::query!("UPDATE destinations SET alerted_at = {since}")
        .statement()
        .await?;

    Ok(source)
}

#[laravel::test]
async fn an_alert_added_while_an_app_is_down_hears_about_it_right_away(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake().with("alerts.test/*", 200);
    alert_to_both().await?;
    let since = laravel::now().timestamp().minus(2.hours());
    let source = app_down_since(since).await?;
    let user = User::factory().create().await?;

    app.post("/alerts")
        .acting_as(&user)
        .form([("kind", "email"), ("target", "new@example.com")])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Alert added. app.test is down right now, so we just sent it.");

    mail.assert_sent_times::<AlertMessage>(1);
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.has_to("new@example.com")
            && sent.mailable().event == "destination.down"
            && sent.subject() == "app.test isn't accepting webhooks"
            && sent.text().is_some_and(|text| {
                text.contains(&format!(
                    "app.test has been down since {}. Webhooks from {} are safe",
                    since.format("%Y-%m-%d %H:%M UTC"),
                    source.name
                )) && !text.contains("secret-path")
            })
    });
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn an_alert_added_while_everything_is_up_sends_nothing(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake();
    Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let user = User::factory().create().await?;

    app.post("/alerts")
        .acting_as(&user)
        .form([("kind", "email"), ("target", "new@example.com")])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Alert added. Send a test to check it arrives.");

    mail.assert_nothing_sent();
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn the_alerts_page_shows_which_apps_are_down_right_now(app: Application) -> laravel::Result<()> {
    let since = laravel::now().timestamp().minus(2.hours());
    let source = app_down_since(since).await?;
    Source::factory()
        .forwarding_to("https://up.test/webhooks")
        .create()
        .await?;
    let user = User::factory().create().await?;

    let page = app.get("/alerts").acting_as(&user).await.assert_inertia();
    page.component("Alerts/Index")
        .has_count("outages", 1)
        .first("outages", |outage| {
            outage
                .equals("host", "app.test")
                .equals("since", since)
                .equals("source_id", source.id)
                .equals("source_name", source.name.as_str())
                .equals("waiting", 2)
        });

    let props = serde_json::to_string(page.page())?;
    assert!(
        !props.contains("secret-path"),
        "the page never shows a destination's path"
    );

    Ok(())
}

#[laravel::test]
async fn alerts_and_deliveries_say_they_come_from_unmissed(app: Application) -> laravel::Result<()> {
    let user_agent = format!("Unmissed/{}", env!("CARGO_PKG_VERSION"));
    let http = client::fake().with("alerts.test/*", 200).with("app.test/*", 200);
    let alert = create!(Alert {
        kind: AlertKind::Webhook,
        target: "https://alerts.test/hook"
    })
    .await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let user = User::factory().create().await?;

    app.post(format!("/alerts/{}/pings", alert.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/alerts");
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;

    http.assert_sent(|request| {
        request.url() == "https://alerts.test/hook" && request.header("user-agent") == Some(user_agent.as_str())
    });
    http.assert_sent(|request| {
        request.url() == "https://app.test/webhooks" && request.header("user-agent") == Some(user_agent.as_str())
    });

    Ok(())
}
