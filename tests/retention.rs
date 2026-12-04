use app::actions::{deliveries, retention, webhooks};
use app::models::{DeliveryAttempt, Source, User, Webhook};
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;

async fn keep_for(source: &mut Source, days: i32) -> laravel::Result<()> {
    update!(source {
        retention_days: Some(days)
    })
    .await?;

    Ok(())
}

async fn still_there(webhook: &Webhook) -> laravel::Result<bool> {
    Ok(Webhook::find(webhook.id).await?.is_some())
}

#[laravel::test]
async fn webhooks_are_kept_forever_by_default(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;

    app.travel(3650.days());

    assert_eq!(retention::prune().await?, 0);
    assert!(still_there(&webhook).await?);

    Ok(())
}

#[laravel::test]
async fn webhooks_older_than_the_source_keeps_them_are_deleted(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let forever = Source::factory()
        .forwarding_to("https://app.test/other")
        .create()
        .await?;
    keep_for(&mut source, 30).await?;

    let old = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let other = webhooks::receive(&forever, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;
    app.travel(20.days());
    let recent = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;
    app.travel(15.days());

    assert_eq!(retention::prune().await?, 1);
    assert!(!still_there(&old).await?);
    assert!(still_there(&recent).await?);
    assert!(still_there(&other).await?);
    assert_eq!(
        DeliveryAttempt::query().count().await?,
        2,
        "the deleted webhook's attempts go with it"
    );

    Ok(())
}

#[laravel::test]
async fn webhooks_still_waiting_to_be_sent_are_kept(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    keep_for(&mut source, 7).await?;
    let waiting = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    app.travel(8.days());
    assert_eq!(retention::prune().await?, 0);
    assert!(still_there(&waiting).await?);

    deliveries::work(10, 1).await?;
    assert_eq!(retention::prune().await?, 1);

    Ok(())
}

#[laravel::test]
async fn retention_is_set_on_the_source_form(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory().create().await?;
    let url = format!("/sources/{}", source.id);

    app.put(&url)
        .acting_as(&user)
        .form([("name", "Stripe"), ("retention_days", "1")])
        .await
        .assert_invalid(&["retention_days"]);

    app.put(&url)
        .acting_as(&user)
        .form([("name", "Stripe"), ("retention_days", "30")])
        .await
        .assert_redirect();
    assert_eq!(Source::find_or_fail(source.id).await?.retention_days, Some(30));

    app.put(&url)
        .acting_as(&user)
        .form([("name", "Stripe"), ("retention_days", "")])
        .await
        .assert_redirect();
    assert_eq!(Source::find_or_fail(source.id).await?.retention_days, None);

    Ok(())
}
