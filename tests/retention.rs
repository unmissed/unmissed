use app::actions::{deliveries, retention, webhooks};
use app::models::{DedupeBy, DeliveryAttempt, DestinationId, Source, User, Webhook, WebhookId};
use laravel::db;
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

    assert_eq!(retention::prune(10).await?.deleted, 0);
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

    assert_eq!(retention::prune(10).await?.deleted, 1);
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
    assert_eq!(retention::prune(10).await?.deleted, 0);
    assert!(still_there(&waiting).await?);

    deliveries::work(10, 1).await?;
    app.travel(4.days());
    assert_eq!(retention::prune(10).await?.deleted, 1);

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
        .form([("name", "Stripe"), ("retention_days", "14")])
        .await
        .assert_redirect();
    assert_eq!(
        Source::find_or_fail(source.id).await?.retention_days,
        Some(14),
        "any number of days from 7 up"
    );

    app.put(&url)
        .acting_as(&user)
        .form([("name", "Stripe"), ("retention_days", "")])
        .await
        .assert_redirect();
    assert_eq!(Source::find_or_fail(source.id).await?.retention_days, None);

    Ok(())
}

#[laravel::test]
async fn webhooks_still_being_retried_are_kept(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("down.test/*", 503).with("app.test/*", 200);
    let mut failing = Source::factory()
        .forwarding_to("https://down.test/webhooks")
        .create()
        .await?;
    let mut working = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    keep_for(&mut failing, 7).await?;
    keep_for(&mut working, 7).await?;
    let retrying = webhooks::receive(&failing, "POST", vec![], b"{}".to_vec()).await?;
    let delivered = webhooks::receive(&working, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;

    app.travel(8.days());

    assert_eq!(retention::prune(10).await?.deleted, 1);
    assert!(still_there(&retrying).await?);
    assert!(!still_there(&delivered).await?);

    Ok(())
}

#[laravel::test]
async fn a_long_backlog_is_deleted_a_few_batches_at_a_time(app: Application) -> laravel::Result<()> {
    let mut source = Source::factory().create().await?;
    keep_for(&mut source, 7).await?;
    let source_id = source.id;
    let ids = (0..1001)
        .map(|_| WebhookId::new().uuid().to_string())
        .collect::<Vec<_>>()
        .join(",");
    db::query!(
        "INSERT INTO webhooks (id, source_id, method, headers, body, size, created_at, updated_at)
         SELECT id, {source_id}, 'POST', '[]'::jsonb, ''::bytea, 0, now(), now()
         FROM unnest(string_to_array({ids}, ',')::uuid[]) AS id"
    )
    .insert()
    .await?;

    app.travel(8.days());

    let first = retention::prune(1).await?;
    assert_eq!((first.deleted, first.more), (1000, true));
    let rest = retention::prune(1).await?;
    assert_eq!((rest.deleted, rest.more), (1, false));

    Ok(())
}

#[laravel::test]
async fn an_old_webhook_sent_again_recently_is_kept_for_a_while(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    keep_for(&mut source, 7).await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;

    app.travel(8.days());
    webhooks::resend(&webhook, &destination_ids(&source).await?).await?;
    deliveries::work(10, 1).await?;

    // Rate limits and down alerts still read this delivery, so it isn't pulled out from under them.
    assert_eq!(retention::prune(10).await?.deleted, 0);

    app.travel(4.days());
    assert_eq!(retention::prune(10).await?.deleted, 1);

    Ok(())
}

#[laravel::test]
async fn an_original_is_kept_while_a_copy_of_it_is(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        dedupe_by: Some(DedupeBy::Content),
        retention_days: Some(7),
    })
    .await?;
    let original = webhooks::receive(&source, "POST", vec![], br#"{"id":1}"#.to_vec()).await?;
    deliveries::work(10, 1).await?;
    app.travel(2.days());
    let copy = webhooks::receive(&source, "POST", vec![], br#"{"id":1}"#.to_vec()).await?;
    assert_eq!(copy.duplicate_of, Some(original.id));

    app.travel(6.days());
    assert_eq!(retention::prune(10).await?.deleted, 0, "the copy is only 6 days old");

    app.travel(2.days());
    assert_eq!(retention::prune(10).await?.deleted, 1);
    assert!(!still_there(&copy).await?);
    assert_eq!(retention::prune(10).await?.deleted, 1);
    assert!(!still_there(&original).await?);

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
