use app::actions::webhooks;
use app::models::{Delivery, DeliveryStatus, Destination, SignatureScheme, Source, User, Webhook};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_source_without_webhooks_shows_no_health(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    forwarding_source().await?;

    assert_health(&app, &user, json!(null)).await;

    Ok(())
}

#[laravel::test]
async fn a_source_whose_webhooks_all_arrived_is_healthy(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = forwarding_source().await?;
    let webhook = receive(&source).await?;
    set_status(&webhook, DeliveryStatus::Delivered).await?;

    assert_health(&app, &user, json!({ "state": "healthy" })).await;

    Ok(())
}

#[laravel::test]
async fn webhooks_turned_away_today_are_counted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = create!(Source {
        name: "Stripe",
        token: Source::new_token(),
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    receive(&source).await?;
    receive(&source).await?;

    assert_health(&app, &user, json!({ "state": "rejected", "count": 2 })).await;

    app.travel(25.hours());

    assert_health(&app, &user, json!({ "state": "healthy" })).await;

    Ok(())
}

#[laravel::test]
async fn deliveries_being_retried_are_counted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = forwarding_source().await?;
    for _ in 0..3 {
        let webhook = receive(&source).await?;
        set_status(&webhook, DeliveryStatus::Retrying).await?;
    }
    receive(&source).await?;

    assert_health(&app, &user, json!({ "state": "retrying", "count": 3 })).await;

    Ok(())
}

#[laravel::test]
async fn webhooks_given_up_on_this_week_are_counted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = forwarding_source().await?;
    let given_up = receive(&source).await?;
    set_status(&given_up, DeliveryStatus::Failed).await?;
    let resent = receive(&source).await?;
    set_status(&resent, DeliveryStatus::Failed).await?;
    resend(&resent, DeliveryStatus::Delivered).await?;

    assert_health(&app, &user, json!({ "state": "gave_up", "count": 1 })).await;

    app.travel(8.days());

    assert_health(&app, &user, json!({ "state": "healthy" })).await;

    Ok(())
}

#[laravel::test]
async fn a_down_app_shows_how_many_webhooks_are_waiting(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = forwarding_source().await?;
    let retrying = receive(&source).await?;
    set_status(&retrying, DeliveryStatus::Retrying).await?;
    receive(&source).await?;
    let delivered = receive(&source).await?;
    set_status(&delivered, DeliveryStatus::Delivered).await?;
    mark_down(&source).await?;

    assert_health(&app, &user, json!({ "state": "down", "count": 2 })).await;

    Ok(())
}

#[laravel::test]
async fn the_worst_state_wins(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut source = forwarding_source().await?;
    let retrying = receive(&source).await?;
    set_status(&retrying, DeliveryStatus::Retrying).await?;
    let failed = receive(&source).await?;
    set_status(&failed, DeliveryStatus::Failed).await?;
    let sending = receive(&source).await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    receive(&source).await?;
    mark_down(&source).await?;

    assert_health(&app, &user, json!({ "state": "down", "count": 2 })).await;

    clear_down(&source).await?;
    assert_health(&app, &user, json!({ "state": "gave_up", "count": 1 })).await;

    set_status(&failed, DeliveryStatus::Delivered).await?;
    assert_health(&app, &user, json!({ "state": "retrying", "count": 1 })).await;

    set_status(&retrying, DeliveryStatus::Delivered).await?;
    assert_health(&app, &user, json!({ "state": "rejected", "count": 1 })).await;

    app.travel(25.hours());
    assert_health(&app, &user, json!({ "state": "sending", "count": 1 })).await;

    set_status(&sending, DeliveryStatus::Delivered).await?;
    assert_health(&app, &user, json!({ "state": "healthy" })).await;

    Ok(())
}

#[laravel::test]
async fn webhooks_still_on_their_way_show_as_sending(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = forwarding_source().await?;
    receive(&source).await?;
    receive(&source).await?;
    let delivered = receive(&source).await?;
    set_status(&delivered, DeliveryStatus::Delivered).await?;

    assert_health(&app, &user, json!({ "state": "sending", "count": 2 })).await;

    Ok(())
}

#[laravel::test]
async fn only_the_down_destinations_waiting_webhooks_are_counted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = forwarding_source().await?;
    let down = destination(&source, "https://app.test/webhooks").await?;
    let up = create!(Destination {
        source_id: source.id,
        url: "https://other.test/webhooks",
    })
    .await?;
    let caught_up = receive(&source).await?;
    set_status_at(&caught_up, &down, DeliveryStatus::Delivered).await?;
    set_status_at(&caught_up, &up, DeliveryStatus::Retrying).await?;
    mark_destination_down(&down).await?;

    assert_health(&app, &user, json!({ "state": "down", "count": 0 })).await;

    let waiting = receive(&source).await?;
    set_status_at(&waiting, &down, DeliveryStatus::Retrying).await?;

    assert_health(&app, &user, json!({ "state": "down", "count": 1 })).await;

    Ok(())
}

#[laravel::test]
async fn a_webhook_retrying_at_two_destinations_counts_once(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = forwarding_source().await?;
    let first = destination(&source, "https://app.test/webhooks").await?;
    let second = create!(Destination {
        source_id: source.id,
        url: "https://other.test/webhooks",
    })
    .await?;
    let webhook = receive(&source).await?;
    set_status_at(&webhook, &first, DeliveryStatus::Retrying).await?;
    set_status_at(&webhook, &second, DeliveryStatus::Retrying).await?;

    assert_health(&app, &user, json!({ "state": "retrying", "count": 1 })).await;

    Ok(())
}

#[laravel::test]
async fn a_rejected_webhook_sent_on_anyway_is_not_counted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut source = forwarding_source().await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    let sent_anyway = receive(&source).await?;
    let destination = destination(&source, "https://app.test/webhooks").await?;
    create!(Delivery {
        webhook_id: sent_anyway.id,
        destination_id: destination.id,
        status: DeliveryStatus::Delivered,
        next_attempt_at: laravel::now(),
    })
    .await?;

    assert_health(&app, &user, json!({ "state": "healthy" })).await;

    receive(&source).await?;

    assert_health(&app, &user, json!({ "state": "rejected", "count": 1 })).await;

    Ok(())
}

#[laravel::test]
async fn each_source_gets_its_own_health(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let busy = create!(Source {
        name: "A busy source",
        token: Source::new_token(),
    })
    .await?;
    create!(Destination {
        source_id: busy.id,
        url: "https://app.test/a",
    })
    .await?;
    let quiet = create!(Source {
        name: "B quiet source",
        token: Source::new_token(),
    })
    .await?;
    create!(Destination {
        source_id: quiet.id,
        url: "https://app.test/b",
    })
    .await?;
    let webhook = receive(&busy).await?;
    set_status(&webhook, DeliveryStatus::Retrying).await?;
    let webhook = receive(&quiet).await?;
    set_status(&webhook, DeliveryStatus::Delivered).await?;

    app.get("/sources")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("sources.0.health", json!({ "state": "retrying", "count": 1 }))
        .equals("sources.1.health", json!({ "state": "healthy" }));

    Ok(())
}

#[laravel::test]
async fn a_sender_without_a_saved_secret_is_flagged(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    create!(Source {
        name: "A unchecked",
        token: Source::new_token(),
        signature_scheme: Some(SignatureScheme::Stripe),
    })
    .await?;
    create!(Source {
        name: "B checked",
        token: Source::new_token(),
        signature_scheme: Some(SignatureScheme::Stripe),
        signing_secret: Some(Source::seal("whsec_test")?),
    })
    .await?;
    create!(Source {
        name: "C no sender",
        token: Source::new_token(),
    })
    .await?;

    app.get("/sources")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("sources.0.signatures_unchecked", true)
        .equals("sources.1.signatures_unchecked", false)
        .equals("sources.2.signatures_unchecked", false);

    Ok(())
}

async fn assert_health(app: &Application, user: &User, health: serde_json::Value) {
    app.get("/sources")
        .acting_as(user)
        .await
        .assert_inertia()
        .first("sources", |source| source.equals("health", health).etc());
}

async fn forwarding_source() -> laravel::Result<Source> {
    Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await
}

async fn receive(source: &Source) -> laravel::Result<Webhook> {
    webhooks::receive(source, "POST", vec![], b"{}".to_vec()).await
}

async fn latest_delivery(webhook: &Webhook) -> laravel::Result<Delivery> {
    Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::id.desc())
        .first_or_fail()
        .await
}

async fn set_status(webhook: &Webhook, status: DeliveryStatus) -> laravel::Result<()> {
    let mut delivery = latest_delivery(webhook).await?;
    update!(delivery { status: status }).await?;

    Ok(())
}

async fn resend(webhook: &Webhook, status: DeliveryStatus) -> laravel::Result<()> {
    let delivery = latest_delivery(webhook).await?;
    create!(Delivery {
        webhook_id: webhook.id,
        destination_id: delivery.destination_id,
        status: status,
        next_attempt_at: laravel::now(),
    })
    .await?;

    Ok(())
}

async fn destination(source: &Source, url: &str) -> laravel::Result<Destination> {
    Destination::query()
        .filter(Destination::source_id.eq(source.id) & Destination::url.eq(url))
        .first_or_fail()
        .await
}

async fn set_status_at(webhook: &Webhook, destination: &Destination, status: DeliveryStatus) -> laravel::Result<()> {
    let mut delivery = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id) & Delivery::destination_id.eq(destination.id))
        .first_or_fail()
        .await?;
    update!(delivery { status: status }).await?;

    Ok(())
}

async fn mark_destination_down(destination: &Destination) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    laravel::db::query!("UPDATE destinations SET alerted_at = {now} WHERE id = {destination.id}")
        .statement()
        .await?;

    Ok(())
}

async fn mark_down(source: &Source) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    laravel::db::query!("UPDATE destinations SET alerted_at = {now} WHERE source_id = {source.id}")
        .statement()
        .await?;

    Ok(())
}

async fn clear_down(source: &Source) -> laravel::Result<()> {
    laravel::db::query!("UPDATE destinations SET alerted_at = NULL WHERE source_id = {source.id}")
        .statement()
        .await?;

    Ok(())
}
