use app::actions::deliveries;
use app::models::{Delivery, Destination, SignatureScheme, Source, User, Webhook};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

const NUL_TYPE: &str = r#"{"type":"a\u0000b"}"#;

async fn source_signed_by(scheme: SignatureScheme) -> laravel::Result<Source> {
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    update!(source {
        signature_scheme: Some(scheme),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;

    Ok(source)
}

async fn latest_webhook(source: &Source) -> laravel::Result<Webhook> {
    Webhook::query()
        .filter(Webhook::source_id.eq(source.id))
        .order_by(Webhook::id.desc())
        .first_or_fail()
        .await
}

#[laravel::test]
async fn a_webhook_keeps_its_event_type(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .body(r#"{"event":"order.shipped","id":7}"#)
        .await
        .assert_ok();

    assert_eq!(
        latest_webhook(&source).await?.event_type.as_deref(),
        Some("order.shipped")
    );

    Ok(())
}

#[laravel::test]
async fn a_rejected_webhook_still_shows_its_event_type(app: Application) -> laravel::Result<()> {
    let source = source_signed_by(SignatureScheme::Github).await?;

    app.post(format!("/in/{}", source.token))
        .header("x-github-event", "issues")
        .body(r#"{"action":"opened"}"#)
        .await
        .assert_unauthorized();

    let webhook = latest_webhook(&source).await?;
    assert!(webhook.rejection.is_some());
    assert_eq!(webhook.event_type.as_deref(), Some("issues.opened"));

    Ok(())
}

#[laravel::test]
async fn a_body_that_isnt_json_is_still_received(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("type=invoice.paid")
        .await
        .assert_ok();

    let webhook = latest_webhook(&source).await?;
    assert_eq!(webhook.event_type, None);
    app.assert_database_count("deliveries", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_webhook_list_shows_event_types_and_tries(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    create!(Destination {
        source_id: source.id,
        url: "https://backup.test/webhooks",
    })
    .await?;

    app.post(format!("/in/{}", source.token))
        .body(r#"{"type":"invoice.paid"}"#)
        .await
        .assert_ok();
    let webhook = latest_webhook(&source).await?;

    let tries = [3, 1];
    let deliveries = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::id)
        .get()
        .await?;
    for (mut delivery, attempts_count) in deliveries.into_iter().zip(tries) {
        update!(delivery {
            attempts_count: attempts_count
        })
        .await?;
    }

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .first("events", |event| {
            event
                .equals("id", webhook.id)
                .equals("event_type", "invoice.paid")
                .equals("destinations_count", 2)
                .equals("most_attempts", 3)
                .etc()
        });

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("webhook.event_type", "invoice.paid");

    Ok(())
}

#[laravel::test]
async fn a_type_with_a_nul_character_is_left_out(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .body(NUL_TYPE)
        .await
        .assert_ok();

    assert_eq!(latest_webhook(&source).await?.event_type, None);

    deliveries::work(10, 1).await?;
    http.assert_sent(|request| request.body() == NUL_TYPE.as_bytes());

    Ok(())
}

#[laravel::test]
async fn a_rejected_webhook_with_a_nul_character_in_its_type_is_kept(app: Application) -> laravel::Result<()> {
    let source = source_signed_by(SignatureScheme::Stripe).await?;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .body(NUL_TYPE)
        .await
        .assert_unauthorized();

    let webhook = latest_webhook(&source).await?;
    assert!(webhook.rejection.is_some());
    assert_eq!(webhook.event_type, None);

    Ok(())
}

#[laravel::test]
async fn a_body_over_1_mb_gets_no_type(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let body = format!(r#"{{"type":"invoice.paid","pad":"{}"}}"#, "a".repeat(1024 * 1024));

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .body(body.clone())
        .await
        .assert_ok();

    let webhook = latest_webhook(&source).await?;
    assert_eq!(webhook.event_type, None);
    assert_eq!(webhook.size, body.len() as i64);
    app.assert_database_count("deliveries", 1).await;

    Ok(())
}
