use app::actions::{deliveries, webhooks};
use app::models::{Destination, RatePer, Source, User};
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;

async fn limited(source: &Source, limit: i32, per: RatePer) -> laravel::Result<Destination> {
    let mut destination = source.destinations().await?.remove(0);
    update!(destination {
        rate_limit: Some(limit),
        rate_limit_per: Some(per),
    })
    .await?;

    Ok(destination)
}

async fn receive(source: &Source, count: usize) -> laravel::Result<()> {
    for _ in 0..count {
        webhooks::receive(source, "POST", vec![], b"{}".to_vec()).await?;
    }

    Ok(())
}

#[laravel::test]
async fn a_destination_gets_no_more_than_its_limit(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    limited(&source, 2, RatePer::Second).await?;
    receive(&source, 5).await?;

    assert_eq!(deliveries::work(10, 1).await?, 2);
    assert_eq!(deliveries::work(10, 1).await?, 0);

    app.travel(2.seconds());
    assert_eq!(deliveries::work(10, 1).await?, 2);

    app.travel(2.seconds());
    assert_eq!(deliveries::work(10, 1).await?, 1);
    app.assert_database_count("delivery_attempts", 5).await;

    Ok(())
}

#[laravel::test]
async fn claimed_deliveries_count_against_the_limit(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    limited(&source, 3, RatePer::Minute).await?;
    receive(&source, 5).await?;

    assert_eq!(deliveries::claim(2).await?.len(), 2);
    assert_eq!(deliveries::claim(10).await?.len(), 1);
    assert_eq!(deliveries::claim(10).await?.len(), 0);

    // Leases from a worker that never reported back expire, and those deliveries are claimed again...
    app.travel(61.seconds());
    assert_eq!(deliveries::claim(10).await?.len(), 3);

    Ok(())
}

#[laravel::test]
async fn other_destinations_are_not_held_back(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/slow")
        .create()
        .await?;
    limited(&source, 1, RatePer::Minute).await?;
    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&user)
        .form([
            ("_form", "new-destination"),
            ("url", "https://app.test/fast"),
            ("signing", "false"),
        ])
        .await
        .assert_redirect();
    receive(&source, 3).await?;

    assert_eq!(deliveries::work(10, 1).await?, 4);

    Ok(())
}

#[laravel::test]
async fn the_limit_is_set_on_the_destination_form(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    let save = |limit: &'static str| {
        app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
            .acting_as(&user)
            .form([
                ("_form", "destination"),
                ("url", "https://app.test/webhooks"),
                ("rate_limit", limit),
                ("rate_limit_per", "minute"),
            ])
    };

    save("0").await.assert_invalid_in("destination", &["rate_limit"]);

    save("120").await.assert_redirect();
    let saved = Destination::find_or_fail(destination.id).await?;
    assert_eq!(saved.rate_limit, Some(120));
    assert_eq!(saved.rate_limit_per, Some(RatePer::Minute));

    save("").await.assert_redirect();
    let saved = Destination::find_or_fail(destination.id).await?;
    assert_eq!(saved.rate_limit, None);
    assert_eq!(saved.rate_limit_per, None);

    Ok(())
}

#[laravel::test]
async fn time_spent_waiting_does_not_use_up_the_retries(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 503);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    limited(&source, 1, RatePer::Minute).await?;
    receive(&source, 1).await?;

    app.travel(80.hours());
    assert_eq!(deliveries::work(10, 1).await?, 1);

    let delivery = app::models::Delivery::query().first_or_fail().await?;
    assert_eq!(delivery.status, app::models::DeliveryStatus::Retrying);

    Ok(())
}
