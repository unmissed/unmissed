use app::actions::{deliveries, webhooks};
use app::models::{Alert, AlertKind, Delivery, DeliveryStatus, Destination, Source, User};
use laravel::db;
use laravel::http::client;
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use app::actions::alerts::{self, AlertMessage};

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
    // Linux clocks count nanoseconds and Postgres keeps microseconds, so the stored recovery would
    // land just before the try that started at the same instant.
    app.freeze_second();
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

/// A down app whose `count` webhooks have each failed once and now back off for hours.
async fn held_for_hours(url: &'static str, count: usize) -> laravel::Result<Destination> {
    let source = Source::factory().forwarding_to(url).create().await?;
    for _ in 0..count {
        webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    }
    deliveries::work(10, 1).await?;

    let now = laravel::now().timestamp();
    let later = now.plus(8.hours());
    db::query!("UPDATE deliveries SET next_attempt_at = {later}")
        .statement()
        .await?;
    db::query!("UPDATE destinations SET alerted_at = {now}")
        .statement()
        .await?;

    Ok(source.destinations().await?.remove(0))
}

async fn edit_destination(
    app: &Application,
    destination: &Destination,
    url: &str,
    rate_limit: &str,
) -> laravel::Result<TestResponse> {
    let user = User::factory().create().await?;
    let source = destination.sources().await?.remove(0);

    Ok(app
        .put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&user)
        .form([("_form", "destination"), ("url", url), ("rate_limit", rate_limit)])
        .follow_redirects()
        .await)
}

async fn due_now() -> laravel::Result<u64> {
    Delivery::query()
        .filter(Delivery::next_attempt_at.le(laravel::now().timestamp()))
        .count()
        .await
}

async fn alert_by_email() -> laravel::Result<()> {
    create!(Alert {
        kind: AlertKind::Email,
        target: "ops@example.com"
    })
    .await?;

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn fixing_a_down_apps_address_sends_what_it_missed_there_now(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake().with("old.test/*", 503).with("new.test/*", 200);
    alert_by_email().await?;
    let destination = held_for_hours("https://old.test/webhooks", 2).await?;

    edit_destination(&app, &destination, "https://new.test/webhooks", "")
        .await?
        .assert_inertia()
        .flash(
            "toast",
            "Destination saved. 2 held webhooks are being sent to the new address now.",
        );

    assert_eq!(due_now().await?, 2);
    // Still down until the new address works, so every alert still hears when it's back.
    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_some());

    deliveries::work(10, 1).await?;

    let delivered = Delivery::query()
        .filter(Delivery::status.eq(DeliveryStatus::Delivered))
        .count()
        .await?;
    assert_eq!(delivered, 2);
    http.assert_sent_count(4);
    http.assert_sent(|request| request.url() == "https://new.test/webhooks");
    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_none());
    mail.assert_sent_times::<AlertMessage>(1);
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.has_to("ops@example.com")
            && sent.mailable().event == "destination.recovered"
            && sent.subject() == "new.test is back"
    });

    Ok(())
}

// The test runtime is single-threaded, so the edit can't land mid-try from inside the HTTP fake.
// These hand the alert actions the destination as the try saw it, before the address changed.
#[laravel::test(app = app_with_mail)]
async fn a_late_answer_from_the_old_address_leaves_the_new_one_alone(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _http = client::fake().with("old.test/*", 503);
    alert_by_email().await?;
    let stale = held_for_hours("https://old.test/webhooks", 1).await?;
    edit_destination(&app, &stale, "https://new.test/webhooks", "")
        .await?
        .assert_ok();

    alerts::delivered(&stale).await?;
    assert!(Destination::find_or_fail(stale.id).await?.alerted_at.is_some());

    db::query!("UPDATE destinations SET alerted_at = NULL")
        .statement()
        .await?;
    let mut delivery = Delivery::query().first().await?.unwrap();
    delivery.attempts_count = alerts::DOWN_AFTER_ATTEMPTS;
    alerts::failed(&stale, &delivery, "it answered 503").await?;
    assert!(Destination::find_or_fail(stale.id).await?.alerted_at.is_none());

    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn other_destination_edits_leave_held_webhooks_waiting(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("old.test/*", 503);
    let destination = held_for_hours("https://old.test/webhooks", 1).await?;

    edit_destination(&app, &destination, "https://old.test/webhooks", "60")
        .await?
        .assert_inertia()
        .flash("toast", "Destination saved.");
    assert_eq!(due_now().await?, 0);

    edit_destination(&app, &destination, "https://new.test/webhooks", "60")
        .await?
        .assert_inertia()
        .flash(
            "toast",
            "Destination saved. 1 held webhook is being sent to the new address now.",
        );
    assert_eq!(due_now().await?, 1);

    Ok(())
}

/// With a mail provider set up, so email alerts really go out. The key never reaches Resend: each
/// test fakes mail.
fn app_with_mail() -> Application {
    app::testing::configure()
        .with_envs([("MAIL_MAILER", "resend"), ("RESEND_API_KEY", "re_test")])
        .create()
}

/// An app that went down a while ago, with `waiting` webhooks held for it.
async fn app_down(url: &'static str, since: Timestamp, waiting: usize) -> laravel::Result<Source> {
    let source = Source::factory().forwarding_to(url).create().await?;
    for _ in 0..waiting {
        webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    }
    db::query!(
        "UPDATE destinations SET alerted_at = {since}
         WHERE id IN (SELECT destination_id FROM connections WHERE source_id = {source.id})"
    )
    .statement()
    .await?;

    Ok(source)
}

async fn add_alert(app: &Application, kind: &str, target: &str) -> laravel::Result<TestResponse> {
    let user = User::factory().create().await?;

    Ok(app
        .post("/alerts")
        .acting_as(&user)
        .form([("kind", kind), ("target", target)])
        .follow_redirects()
        .await)
}

#[laravel::test(app = app_with_mail)]
async fn an_alert_added_while_an_app_is_down_hears_about_it_right_away(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake().with("alerts.test/*", 200);
    alert_to_both().await?;
    let since = laravel::now().timestamp().minus(2.hours());
    let source = app_down("https://app.test/secret-path?token=abc", since, 2).await?;

    add_alert(&app, "email", "new@example.com")
        .await?
        .assert_inertia()
        .flash("toast", "Alert added. app.test is down right now, so we just sent it.");

    mail.assert_sent_times::<AlertMessage>(1);
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.has_to("new@example.com")
            && sent.mailable().event == "destination.down"
            && sent.subject() == "app.test isn't accepting webhooks"
            && sent.text().is_some_and(|text| {
                text.starts_with(&format!(
                    "app.test has been down since {}. 2 webhooks from {} are safe: Unmissed is holding them and will keep retrying. We'll tell you when it's back.",
                    since.format("%Y-%m-%d %H:%M UTC"),
                    source.name
                )) && !text.contains("secret-path")
            })
    });
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn a_late_alert_says_how_many_webhooks_are_safe(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let since = laravel::now().timestamp().minus(2.hours());
    let time = since.format("%Y-%m-%d %H:%M UTC");
    app_down("https://none.test/hooks", since, 0).await?;
    let one = app_down("https://one.test/hooks", since, 1).await?;

    add_alert(&app, "email", "new@example.com").await?;

    mail.assert_sent_times::<AlertMessage>(2);
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.subject() == "none.test isn't accepting webhooks"
            && sent.text().is_some_and(|text| {
                text.starts_with(&format!(
                    "none.test has been down since {time}. We'll tell you when it's back."
                ))
            })
    });
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.subject() == "one.test isn't accepting webhooks"
            && sent.text().is_some_and(|text| {
                text.starts_with(&format!(
                    "one.test has been down since {time}. 1 webhook from {} is safe: Unmissed is holding it and will keep retrying. We'll tell you when it's back.",
                    one.name
                ))
            })
    });

    Ok(())
}

#[laravel::test]
async fn an_alert_added_with_several_apps_down_gets_each_of_them(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake().with("alerts.test/*", 200).with("new.test/*", 200);
    alert_to_both().await?;
    let since = laravel::now().timestamp().minus(2.hours());
    app_down("https://app.test/hooks", since, 1).await?;
    app_down("https://other.test/hooks", since, 1).await?;

    add_alert(&app, "webhook", "https://new.test/hook")
        .await?
        .assert_inertia()
        .flash(
            "toast",
            "Alert added. 2 apps are down right now, so we just sent those alerts.",
        );

    http.assert_sent_count(2);
    http.assert_not_sent(|request| request.url().contains("alerts.test"));
    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn an_alert_that_cannot_be_reached_is_still_added(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("alerts.test/*", client::failed_connection());
    let since = laravel::now().timestamp().minus(2.hours());
    app_down("https://app.test/hooks", since, 1).await?;
    app_down("https://other.test/hooks", since, 1).await?;

    add_alert(&app, "webhook", "https://alerts.test/hook")
        .await?
        .assert_inertia()
        .component("Alerts/Index")
        .flash(
            "toast",
            "Alert added, but it couldn't be reached. Send a test to check it.",
        );

    app.assert_database_count("alerts", 1).await;

    Ok(())
}

#[laravel::test]
async fn an_email_alert_without_a_mail_provider_sends_nothing_late(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let since = laravel::now().timestamp().minus(2.hours());
    app_down("https://app.test/hooks", since, 1).await?;

    add_alert(&app, "email", "new@example.com")
        .await?
        .assert_inertia()
        .flash("toast", "Alert added. Send a test to check it arrives.");

    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn an_alert_added_while_everything_is_up_sends_nothing(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake();
    Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    add_alert(&app, "email", "new@example.com")
        .await?
        .assert_inertia()
        .flash("toast", "Alert added. Send a test to check it arrives.");

    mail.assert_nothing_sent();
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn the_alerts_page_shows_which_apps_are_down_right_now(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let since = laravel::now().timestamp().minus(2.hours());
    let source = app_down("https://app.test/secret-path?token=abc", since, 2).await?;
    let destination = source.destinations().await?.remove(0);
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
                .equals("destination_id", destination.id)
                .equals("sources", json!([source.name]))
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

#[laravel::test]
async fn a_senders_own_user_agent_reaches_the_app_unchanged(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    webhooks::receive(
        &source,
        "POST",
        vec![(
            "user-agent".to_owned(),
            "Stripe/1.0 (+https://stripe.com/docs/webhooks)".to_owned(),
        )],
        b"{}".to_vec(),
    )
    .await?;
    deliveries::work(10, 1).await?;

    http.assert_sent(|request| {
        request.url() == "https://app.test/webhooks"
            && request.header("user-agent") == Some("Stripe/1.0 (+https://stripe.com/docs/webhooks)")
    });

    Ok(())
}
