use app::actions::actor::Actor;
use app::actions::{connections, deliveries, webhooks};
use app::models::{ApiToken, Delivery, DeliveryStatus, Source, StopReason, User, Webhook};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

async fn token_for(user: &User) -> laravel::Result<String> {
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: user.id,
        name: "My laptop",
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    Ok(token)
}

/// A webhook app.test turned away once, so it's waiting to be tried again.
async fn retrying() -> laravel::Result<(Source, Webhook, Delivery)> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;
    let delivery = Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
        .await?
        .unwrap();
    assert_eq!(delivery.status, DeliveryStatus::Retrying);

    Ok((source, webhook, delivery))
}

#[laravel::test]
async fn a_send_stopped_by_a_disconnect_says_so(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 500);
    let admin = User::factory().create().await?;
    let (source, webhook, delivery) = retrying().await?;
    let destination = source.destinations().await?.remove(0);

    connections::disconnect(&Actor::session(admin.clone()), &source, &destination).await?;

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("deliveries.0.status", "failed")
        .equals("deliveries.0.stop_reason", "disconnected");

    let token = token_for(&admin).await?;
    app.get(format!("/api/v1/webhooks/{}", webhook.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("deliveries.0.status", "failed")
        .assert_json_path("deliveries.0.last_error", StopReason::Disconnected.message())
        .assert_json_missing_path("deliveries.0.stop_reason");

    assert_eq!(
        Delivery::find_or_fail(delivery.id).await?.stop_reason(),
        Some(StopReason::Disconnected)
    );

    Ok(())
}

#[laravel::test]
async fn a_send_replaced_by_a_newer_resend_says_so(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 500);
    let member = User::factory().member().create().await?;
    let (_, webhook, mut delivery) = retrying().await?;
    // Word for word as the migration that kept one unfinished send per destination left older ones.
    update!(delivery {
        status: DeliveryStatus::Failed,
        last_error: Some("Replaced by a newer resend to this destination.".to_owned()),
    })
    .await?;

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&member)
        .await
        .assert_inertia()
        .equals("deliveries.0.stop_reason", "replaced");

    let token = token_for(&member).await?;
    app.get(format!("/api/v1/webhooks/{}", webhook.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path(
            "deliveries.0.last_error",
            "Replaced by a newer resend to this destination.",
        );

    Ok(())
}

#[laravel::test]
async fn a_send_unmissed_gave_up_on_wasnt_stopped(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 500);
    let viewer = User::factory().viewer().create().await?;
    let (_, webhook, mut delivery) = retrying().await?;
    update!(delivery {
        status: DeliveryStatus::Failed
    })
    .await?;

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .equals("deliveries.0.status", "failed")
        .equals("deliveries.0.stop_reason", Value::Null);

    Ok(())
}

#[laravel::test]
async fn only_a_failed_send_has_a_stop_reason(_app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 500);
    let (_, _, mut delivery) = retrying().await?;
    update!(delivery {
        last_error: Some(StopReason::Disconnected.message().to_owned()),
    })
    .await?;

    assert_eq!(delivery.stop_reason(), None);

    Ok(())
}
