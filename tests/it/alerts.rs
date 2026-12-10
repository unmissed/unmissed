use app::actions::{deliveries, webhooks};
use app::models::{Alert, AlertKind, AuditEntry, Delivery, DeliveryStatus, Destination, Source, User};
use laravel::config::mail::MailerConfig;
use laravel::db::{self, AssertSqlSafe};
use laravel::http::client;
use laravel::mail;
use laravel::model::create;
use laravel::task;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;
use std::time::{Duration, Instant};

use app::actions::alerts::{self, AlertMessage};

async fn alert_to_both() -> laravel::Result<()> {
    create!(Alert {
        name: "Ops",
        kind: AlertKind::Email,
        target: "ops@example.com"
    })
    .await?;
    create!(Alert {
        name: "Hook",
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

    app.post("/alert-tests")
        .acting_as(&user)
        .form([("kind", "email"), ("target", "test@example.com")])
        .await
        .assert_redirect_to("/alerts");
    mail.assert_sent_where::<AlertMessage>(|sent| sent.has_to("test@example.com") && sent.mailable().event == "test");
    app.assert_database_count("alerts", 1).await;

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
        name: "Ops",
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
    // The outage was old.test's, so new.test doesn't start out down.
    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_none());

    deliveries::work(10, 1).await?;

    let delivered = Delivery::query()
        .filter(Delivery::status.eq(DeliveryStatus::Delivered))
        .count()
        .await?;
    assert_eq!(delivered, 2);
    http.assert_sent_count(4);
    http.assert_sent(|request| request.url() == "https://new.test/webhooks");
    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_none());
    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn a_new_address_that_fails_too_goes_down_under_its_own_name(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _http = client::fake().with("old.test/*", 503).with("new.test/*", 503);
    alert_by_email().await?;
    let source = Source::factory()
        .forwarding_to("https://old.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    for _ in 0..alerts::DOWN_AFTER_ATTEMPTS {
        deliveries::work(10, 1).await?;
        app.travel(1.hours());
    }
    mail.assert_sent_times::<AlertMessage>(1);
    let destination = source.destinations().await?.remove(0);

    edit_destination(&app, &destination, "https://new.test/webhooks", "")
        .await?
        .assert_ok();
    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_none());

    // One blip at the new address doesn't page anyone, whatever the old one did.
    for _ in 1..alerts::DOWN_AFTER_ATTEMPTS {
        deliveries::work(10, 1).await?;
        app.travel(1.hours());
    }
    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_none());
    mail.assert_sent_times::<AlertMessage>(1);

    deliveries::work(10, 1).await?;
    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_some());
    mail.assert_sent_times::<AlertMessage>(2);
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.mailable().event == "destination.down" && sent.subject() == "new.test isn't accepting webhooks"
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
    // The new address is down too.
    let now = laravel::now().timestamp();
    db::query!("UPDATE destinations SET alerted_at = {now}")
        .statement()
        .await?;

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

#[laravel::test(app = app_with_mail)]
async fn a_destination_no_source_sends_to_doesnt_go_down(_app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _http = client::fake().with("old.test/*", 503);
    alert_by_email().await?;
    let destination = held_for_hours("https://old.test/webhooks", 1).await?;
    db::query!("UPDATE destinations SET alerted_at = NULL")
        .statement()
        .await?;
    db::query!("DELETE FROM connections").statement().await?;

    let mut delivery = Delivery::query().first().await?.unwrap();
    delivery.attempts_count = alerts::DOWN_AFTER_ATTEMPTS;
    alerts::failed(&destination, &delivery, "it answered 503").await?;

    assert!(Destination::find_or_fail(destination.id).await?.alerted_at.is_none());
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

    add_alert(&app, "email", "new@example.com")
        .await?
        .assert_inertia()
        .flash(
            "toast",
            "Alert added. 2 apps are down right now, so we just sent an alert about them.",
        );

    mail.assert_sent_times::<AlertMessage>(1);
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.subject() == "2 apps aren't accepting webhooks"
            && sent.text().is_some_and(|text| {
                text.starts_with(&format!(
                    "none.test has been down since {time}.\none.test has been down since {time}. 1 webhook from {} is safe: Unmissed is holding it and will keep retrying.\n\nWe'll tell you as each one comes back.\n\nhttp",
                    one.name
                )) && text.ends_with("/destinations")
            })
    });

    Ok(())
}

#[laravel::test]
async fn an_alert_added_with_several_apps_down_hears_about_them_in_one_message(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    let http = client::fake().with("alerts.test/*", 200).with("new.test/*", 200);
    alert_to_both().await?;
    let since = laravel::now().timestamp().minus(2.hours());
    for url in [
        "https://app.test/hooks",
        "https://other.test/hooks",
        "https://third.test/hooks",
    ] {
        app_down(url, since, 1).await?;
    }

    add_alert(&app, "webhook", "https://new.test/hook")
        .await?
        .assert_inertia()
        .flash(
            "toast",
            "Alert added. 3 apps are down right now, so we just sent an alert about them.",
        );

    http.assert_sent_count(1);
    http.assert_sent(|request| {
        serde_json::from_slice::<serde_json::Value>(request.body()).is_ok_and(|body| {
            let message = body["message"].as_str().unwrap_or_default();
            body["subject"] == "3 apps aren't accepting webhooks"
                && ["app.test", "other.test", "third.test"]
                    .iter()
                    .all(|host| message.contains(&format!("{host} has been down since")))
        })
    });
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
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let user = User::factory().create().await?;

    app.post("/alert-tests")
        .acting_as(&user)
        .form([("kind", "webhook"), ("target", "https://alerts.test/hook")])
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

const SLACK_URL: &str = "https://hooks.slack.com/services/T000/B000/slack-secret";
const DISCORD_URL: &str = "https://discord.com/api/webhooks/123/discord-secret";

/// Each entry as its sentence, then the lines under it, joined with " | ".
async fn audit_log() -> laravel::Result<Vec<String>> {
    Ok(AuditEntry::query()
        .order_by(AuditEntry::id)
        .get()
        .await?
        .iter()
        .map(|entry| [vec![entry.sentence()], entry.lines()].concat().join(" | "))
        .collect())
}

#[laravel::test]
async fn each_type_of_alert_is_added_with_a_name_and_shown_by_its_host(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (name, kind, target) in [
        ("Ops", "email", "ops@example.com"),
        ("#incidents", "slack", SLACK_URL),
        ("", "discord", DISCORD_URL),
        ("Pager", "webhook", "https://alerts.test/hook?token=webhook-secret"),
    ] {
        app.post("/alerts")
            .acting_as(&user)
            .form([("name", name), ("kind", kind), ("target", target)])
            .await
            .assert_redirect_to("/alerts");
    }

    app.get("/alerts")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("alerts", 4)
        .equals("alerts.0.name", "Ops")
        .equals("alerts.0.to", "ops@example.com")
        .equals("alerts.1.name", "#incidents")
        .equals("alerts.1.kind", "slack")
        .equals("alerts.1.to", "hooks.slack.com")
        .equals("alerts.2.name", "Discord")
        .equals("alerts.2.to", "discord.com")
        .equals("alerts.3.to", "alerts.test")
        .equals("alerts.3.enabled", true);

    let log = audit_log().await?.join("\n");
    assert!(
        log.contains("added the Slack alert #incidents (hooks.slack.com)."),
        "{log}"
    );
    assert!(!log.contains("secret"), "{log}");

    Ok(())
}

#[laravel::test]
async fn a_url_must_fit_its_type(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (kind, target, message) in [
        (
            "discord",
            SLACK_URL,
            "That's a Slack URL. Choose Slack, or paste a Discord webhook URL, like https://discord.com/api/webhooks/…",
        ),
        (
            "slack",
            DISCORD_URL,
            "That's a Discord URL. Choose Discord, or paste a Slack incoming webhook URL, like https://hooks.slack.com/services/…",
        ),
        (
            "slack",
            "hooks.slack.com/services/T/B/x",
            "Paste a Slack incoming webhook URL, like https://hooks.slack.com/services/…",
        ),
        (
            "discord",
            "https://example.com/api/webhooks/1/x",
            "Paste a Discord webhook URL, like https://discord.com/api/webhooks/…",
        ),
        (
            "webhook",
            "not a url",
            "Enter a full URL, like https://your-app.com/alerts.",
        ),
        ("email", "not an email", "Enter an email address, like you@example.com."),
    ] {
        app.post("/alerts")
            .acting_as(&user)
            .form([("kind", kind), ("target", target)])
            .await
            .assert_invalid_messages(&[("target", message)]);
    }

    app.assert_database_count("alerts", 0).await;

    Ok(())
}

#[laravel::test]
async fn an_alert_is_edited_in_place_and_logged_without_its_secret(app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let user = User::factory().create().await?;
    let alert = create!(Alert {
        name: "Ops",
        kind: AlertKind::Webhook,
        target: SLACK_URL,
    })
    .await?;

    app.put(format!("/alerts/{}", alert.id))
        .acting_as(&user)
        .form([("name", "Dev chat"), ("kind", "discord"), ("target", DISCORD_URL)])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Alert saved. Send a test to check it arrives.");

    let saved = Alert::find_or_fail(alert.id).await?;
    assert_eq!(
        (saved.name.as_str(), saved.kind, saved.target.as_str()),
        ("Dev chat", AlertKind::Discord, DISCORD_URL)
    );

    app.put(format!("/alerts/{}", alert.id))
        .acting_as(&user)
        .form([
            ("name", "Dev chat"),
            ("kind", "discord"),
            ("target", "https://discord.com/api/webhooks/456/rotated-secret"),
        ])
        .await
        .assert_redirect_to("/alerts");

    let who = &user.email;
    assert_eq!(
        audit_log().await?,
        [
            format!(
                "{who} changed 3 settings on Ops. | Renamed it to Dev chat. | Changed the type from webhook to Discord. | Changed the address from hooks.slack.com to discord.com."
            ),
            format!("{who} changed the address on Dev chat."),
        ]
    );

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn a_paused_alert_gets_nothing_until_it_is_back_on(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _http = client::fake().with("app.test/*", 503);
    let user = User::factory().create().await?;
    let paused = create!(Alert {
        name: "Ops",
        kind: AlertKind::Email,
        target: "paused@example.com",
    })
    .await?;
    create!(Alert {
        name: "On call",
        kind: AlertKind::Email,
        target: "on@example.com",
    })
    .await?;

    app.post(format!("/alerts/{}/pause", paused.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Alert paused. It gets nothing until you turn it back on.")
        .equals("alerts.0.enabled", false);

    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;
    retry(&app, 2).await?;

    mail.assert_sent_times::<AlertMessage>(1);
    mail.assert_sent_where::<AlertMessage>(|sent| sent.has_to("on@example.com"));

    let caught_up = alerts::catch_up(&Alert::find_or_fail(paused.id).await?).await;
    assert_eq!(caught_up.down, 0);
    mail.assert_sent_times::<AlertMessage>(1);

    app.delete(format!("/alerts/{}/pause", paused.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Alert is on. app.test is down right now, so we just sent it.");
    mail.assert_sent_times::<AlertMessage>(2);
    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.has_to("paused@example.com") && sent.mailable().event == "destination.down"
    });

    let log = audit_log().await?.join("\n");
    assert!(
        log.contains("paused the email alert Ops (paused@example.com)."),
        "{log}"
    );
    assert!(
        log.contains("turned the email alert Ops (paused@example.com) back on."),
        "{log}"
    );

    Ok(())
}

#[laravel::test]
async fn a_test_checks_what_was_typed_before_it_is_saved(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("hooks.slack.com/*", 200).with("discord.com/*", 404);
    let user = User::factory().create().await?;

    app.post("/alert-tests")
        .acting_as(&user)
        .form([("kind", "slack"), ("target", SLACK_URL)])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Test sent.");
    http.assert_sent(|request| {
        request.url() == SLACK_URL
            && serde_json::from_slice::<serde_json::Value>(request.body())
                .is_ok_and(|body| body["text"] == "Unmissed alerts work" && body["blocks"].is_array())
    });

    app.post("/alert-tests")
        .acting_as(&user)
        .form([("kind", "discord"), ("target", DISCORD_URL)])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "The test didn't go through: the alert URL answered 404 Not Found",
        );

    app.post("/alert-tests")
        .acting_as(&user)
        .form([("kind", "discord"), ("target", SLACK_URL)])
        .await
        .assert_invalid(&["target"]);

    app.assert_database_count("alerts", 0).await;
    let log = audit_log().await?.join("\n");
    assert!(log.contains("sent a test Slack alert to hooks.slack.com."), "{log}");
    assert!(!log.contains("secret"), "{log}");

    Ok(())
}

fn down_message() -> AlertMessage {
    AlertMessage {
        event: "destination.down",
        subject: "app.test isn't accepting webhooks".to_owned(),
        body: "app.test has failed 3 times in a row (503). Webhooks from <Stripe> & co are safe.".to_owned(),
        url: Some("https://unmissed.test/destinations/dst_1".to_owned()),
    }
}

#[test]
fn slack_gets_a_message_it_renders_with_a_link() {
    assert_eq!(
        alerts::payload(AlertKind::Slack, &down_message()),
        json!({
            "text": "app.test isn't accepting webhooks",
            "blocks": [{
                "type": "section",
                "text": {
                    "type": "mrkdwn",
                    "text": "*app.test isn't accepting webhooks*\napp.test has failed 3 times in a row (503). Webhooks from &lt;Stripe&gt; &amp; co are safe.\n<https://unmissed.test/destinations/dst_1|Open in Unmissed>",
                },
            }],
        })
    );
}

#[test]
fn discord_gets_an_embed_that_mentions_no_one() {
    assert_eq!(
        alerts::payload(AlertKind::Discord, &down_message()),
        json!({
            "embeds": [{
                "title": "app.test isn't accepting webhooks",
                "description": "app.test has failed 3 times in a row (503). Webhooks from <Stripe> & co are safe.\n\n[Open in Unmissed](https://unmissed.test/destinations/dst_1)",
                "color": 0xB91C1C,
            }],
            "allowed_mentions": { "parse": [] },
        })
    );
}

#[test]
fn a_long_message_is_cut_to_fit_slack_and_discord() {
    let message = AlertMessage {
        body: "x".repeat(10_000),
        ..down_message()
    };

    let slack = alerts::payload(AlertKind::Slack, &message);
    let text = slack["blocks"][0]["text"]["text"].as_str().unwrap();
    assert!(text.chars().count() <= 3000, "{}", text.len());
    assert!(text.ends_with("…\n<https://unmissed.test/destinations/dst_1|Open in Unmissed>"));

    let discord = alerts::payload(AlertKind::Discord, &message);
    let description = discord["embeds"][0]["description"].as_str().unwrap();
    assert!(description.chars().count() <= 4096);
    assert!(description.ends_with("…\n\n[Open in Unmissed](https://unmissed.test/destinations/dst_1)"));
}

#[test]
fn a_webhook_gets_the_same_json_as_before() {
    let text = "app.test isn't accepting webhooks\napp.test has failed 3 times in a row (503). Webhooks from <Stripe> & co are safe.\nhttps://unmissed.test/destinations/dst_1";

    assert_eq!(
        alerts::payload(AlertKind::Webhook, &down_message()),
        json!({
            "event": "destination.down",
            "subject": "app.test isn't accepting webhooks",
            "message": "app.test has failed 3 times in a row (503). Webhooks from <Stripe> & co are safe.",
            "url": "https://unmissed.test/destinations/dst_1",
            "text": text,
            "content": text,
        })
    );
}

#[path = "../../database/migrations/2026_12_18_110553_name_and_pause_alerts.rs"]
mod name_and_pause_alerts;

#[laravel::test]
async fn existing_alerts_get_a_name_their_kind_and_stay_on(_app: Application) -> laravel::Result<()> {
    for statement in [
        "CREATE SCHEMA before_alert_names",
        "SET LOCAL search_path TO before_alert_names",
        "CREATE TABLE alerts (id uuid PRIMARY KEY, kind varchar(10) NOT NULL, target text NOT NULL,
         created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now())",
        "INSERT INTO alerts (id, kind, target) VALUES
         ('00000000-0000-7000-8000-000000000001', 'email', 'ops@example.com'),
         ('00000000-0000-7000-8000-000000000002', 'webhook', 'https://hooks.slack.com/services/T/B/x'),
         ('00000000-0000-7000-8000-000000000003', 'webhook', 'https://hooks.slack.com/triggers/T/1/x'),
         ('00000000-0000-7000-8000-000000000004', 'webhook', 'https://discordapp.com/api/webhooks/1/x'),
         ('00000000-0000-7000-8000-000000000005', 'webhook', 'https://alerts.test/hook'),
         ('00000000-0000-7000-8000-000000000006', 'webhook', 'https://ptb.discord.com/api/v10/webhooks/1/x'),
         ('00000000-0000-7000-8000-000000000007', 'webhook', 'https://ptb.discordapp.com/api/webhooks/1/x')",
    ] {
        db::default_connection()?
            .query(AssertSqlSafe(statement.to_owned()))
            .statement()
            .await?;
    }

    db::transaction(async |tx| name_and_pause_alerts::migrate(tx).await).await?;

    let rows = db::default_connection()?
        .query("SELECT concat_ws(' ', kind, name, enabled) FROM alerts ORDER BY id")
        .select_as::<String>()
        .await?;
    assert_eq!(
        rows,
        [
            "email Email t",
            "slack Slack t",
            "webhook Webhook t",
            "discord Discord t",
            "webhook Webhook t",
            "discord Discord t",
            "webhook Webhook t",
        ]
    );

    Ok(())
}

#[laravel::test]
async fn a_discord_url_with_an_api_version_is_accepted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/alerts")
        .acting_as(&user)
        .form([
            ("kind", "discord"),
            ("target", "https://ptb.discord.com/api/v10/webhooks/1/x"),
        ])
        .await
        .assert_redirect_to("/alerts");
    app.post("/alerts")
        .acting_as(&user)
        .form([
            ("kind", "discord"),
            ("target", "https://discord.com/api/vx/webhooks/1/x"),
        ])
        .await
        .assert_invalid(&["target"]);

    app.assert_database_count("alerts", 1).await;

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn a_new_address_hears_about_apps_already_down_but_a_new_type_does_not(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let alert = create!(Alert {
        name: "Ops",
        kind: AlertKind::Email,
        target: "ops@example.com",
    })
    .await?;
    let paused = create!(Alert {
        name: "Paused",
        kind: AlertKind::Email,
        target: "paused@example.com",
        enabled: false,
    })
    .await?;
    app_down("https://app.test/hooks", laravel::now().timestamp().minus(2.hours()), 1).await?;
    let edit = |alert: &Alert, name: &'static str, target: &'static str| {
        app.put(format!("/alerts/{}", alert.id))
            .acting_as(&user)
            .form([("name", name), ("kind", "email"), ("target", target)])
            .follow_redirects()
    };

    edit(&alert, "Renamed", "ops@example.com")
        .await
        .assert_inertia()
        .flash("toast", "Alert saved.");
    mail.assert_nothing_sent();

    edit(&paused, "Paused", "moved-while-paused@example.com")
        .await
        .assert_inertia()
        .flash("toast", "Alert saved.");
    mail.assert_nothing_sent();

    edit(&alert, "Renamed", "new@example.com")
        .await
        .assert_inertia()
        .flash("toast", "Alert saved. app.test is down right now, so we just sent it.");
    mail.assert_sent_times::<AlertMessage>(1);
    mail.assert_sent_where::<AlertMessage>(|sent| sent.has_to("new@example.com"));

    Ok(())
}

#[laravel::test]
async fn an_alert_already_on_is_not_caught_up_again(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("alerts.test/*", 200);
    let user = User::factory().create().await?;
    let alert = create!(Alert {
        name: "Hook",
        kind: AlertKind::Webhook,
        target: "https://alerts.test/hook",
    })
    .await?;
    app_down("https://app.test/hooks", laravel::now().timestamp().minus(2.hours()), 1).await?;

    app.delete(format!("/alerts/{}/pause", alert.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Alert is on.");

    http.assert_nothing_sent();
    app.assert_database_count("audit_entries", 0).await;

    Ok(())
}

#[laravel::test]
async fn an_email_test_without_a_mail_provider_says_where_it_went(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/alert-tests")
        .acting_as(&user)
        .form([("kind", "email"), ("target", "ops@example.com")])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "This server can't send email yet, so the test went to its log.",
        );

    Ok(())
}

#[test]
fn slack_text_fits_once_escaped_and_never_cuts_an_entity() {
    let message = AlertMessage {
        subject: "<b>".repeat(100),
        body: "a & b > c ".repeat(600),
        url: Some(format!(
            "https://unmissed.example.com/{}/destinations/dst_1",
            "long-path".repeat(80)
        )),
        ..down_message()
    };

    let slack = alerts::payload(AlertKind::Slack, &message);
    let text = slack["blocks"][0]["text"]["text"].as_str().unwrap();
    assert!(text.chars().count() <= 3000, "{}", text.chars().count());
    assert!(text.starts_with("*&lt;b&gt;"), "{text}");
    assert!(text.ends_with("/destinations/dst_1|Open in Unmissed>"), "{text}");
    let unescaped = text.replace("&amp;", "").replace("&lt;", "").replace("&gt;", "");
    assert!(!unescaped.contains('&'), "{text}");

    let message = AlertMessage {
        url: Some(format!("https://unmissed.test/{}", "x".repeat(2000))),
        ..message
    };
    let slack = alerts::payload(AlertKind::Slack, &message);
    let text = slack["blocks"][0]["text"]["text"].as_str().unwrap();
    assert!(text.chars().count() <= 3000, "{}", text.chars().count());
    assert!(!text.contains("Open in Unmissed"), "{text}");
}

#[test]
fn a_long_link_still_fits_discord() {
    let link = format!("https://unmissed.example.com/{}/destinations/dst_1", "a".repeat(800));
    let message = AlertMessage {
        body: "x".repeat(10_000),
        url: Some(link.clone()),
        ..down_message()
    };

    let discord = alerts::payload(AlertKind::Discord, &message);
    let description = discord["embeds"][0]["description"].as_str().unwrap();
    assert!(description.chars().count() <= 4096, "{}", description.chars().count());
    assert!(description.ends_with(&format!("…\n\n[Open in Unmissed]({link})")));

    let message = AlertMessage {
        url: Some(format!("https://unmissed.test/{}", "x".repeat(2000))),
        ..message
    };
    let discord = alerts::payload(AlertKind::Discord, &message);
    let description = discord["embeds"][0]["description"].as_str().unwrap();
    assert!(description.chars().count() <= 4096, "{}", description.chars().count());
    assert!(!description.contains("Open in Unmissed"));
}

#[laravel::test]
async fn an_email_alert_needs_one_whole_address(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for target in [
        "ops@example.com, dev@example.com",
        "ops@example.com dev@example.com",
        "ops@example.com;dev@example.com",
        "ops@",
        "@example.com",
        "ops@@example.com",
        "Ops <ops@example.com>",
    ] {
        app.post("/alerts")
            .acting_as(&user)
            .form([("kind", "email"), ("target", target)])
            .await
            .assert_invalid_messages(&[("target", "Enter an email address, like you@example.com.")]);
    }

    app.post("/alerts")
        .acting_as(&user)
        .form([("kind", "email"), ("target", "Ops.Team+alerts@example.co.uk")])
        .await
        .assert_redirect_to("/alerts");
    app.assert_database_count("alerts", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_test_that_cannot_connect_never_keeps_the_url_secret(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("hooks.slack.com/*", client::failed_connection());
    let user = User::factory().create().await?;

    app.post("/alert-tests")
        .acting_as(&user)
        .form([("kind", "slack"), ("target", SLACK_URL)])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "The test didn't go through: the HTTP request to https://hooks.slack.com failed: the connection failed (faked)",
        );

    Ok(())
}

#[laravel::test]
async fn editing_a_paused_alert_keeps_it_paused_and_sends_it_nothing(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("new.test/*", 200);
    let user = User::factory().create().await?;
    let alert = create!(Alert {
        name: "Hook",
        kind: AlertKind::Webhook,
        target: "https://alerts.test/hook",
    })
    .await?;
    db::query!("UPDATE alerts SET enabled = false WHERE id = {alert.id}")
        .statement()
        .await?;
    app_down("https://app.test/hooks", laravel::now().timestamp().minus(2.hours()), 1).await?;

    app.put(format!("/alerts/{}", alert.id))
        .acting_as(&user)
        .form([
            ("name", "Hook"),
            ("kind", "webhook"),
            ("target", "https://new.test/hook"),
        ])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Alert saved.");

    http.assert_nothing_sent();
    assert!(!Alert::find_or_fail(alert.id).await?.enabled);
    assert_eq!(
        audit_log().await?,
        [format!(
            "{} changed the address on Hook from alerts.test to new.test.",
            user.email
        )]
    );

    Ok(())
}

/// A mail server that takes the email and never answers.
struct SilentMailServer;

impl mail::Transport for SilentMailServer {
    async fn send(&self, _email: &mail::Email) -> laravel::Result<mail::SentMessage> {
        std::future::pending().await
    }
}

fn app_with_silent_mail() -> Application {
    app::testing::configure()
        .with_config(|config, _| {
            config.mail.add_mailer("silent", MailerConfig::custom("silent"));
            config.mail.default = "silent".to_owned();
        })
        .with_services(|app| {
            app.mail().extend("silent", async |_app, _mailer| Ok(SilentMailServer));
        })
        .create()
}

#[laravel::test(app = app_with_silent_mail)]
async fn a_mail_server_that_never_answers_holds_up_no_other_alert(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("alerts.test/*", 200);
    alert_to_both().await?;

    // The email alert comes first, and the webhook alert still goes straight away.
    assert!(task::timeout(1.seconds(), alerts::send(&down_message())).await.is_err());
    http.assert_sent(|request| request.url() == "https://alerts.test/hook");

    let started = Instant::now();
    alerts::send(&down_message()).await;
    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    http.assert_sent_count(2);

    Ok(())
}
