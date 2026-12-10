use app::models::{Alert, Delivery, DeliveryStatus, Destination, Source, User, Webhook};
use app::seeders;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_seeded_account_can_log_in_and_see_its_sources(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;

    app.post("/login")
        .form([("email", seeders::EMAIL), ("password", seeders::PASSWORD)])
        .await
        .assert_authenticated();
    let user = User::first_where(User::email.eq(seeders::EMAIL))
        .await?
        .expect("the seed adds the dev account");
    app.get("/sources")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("Stripe")
        .assert_see("GitHub")
        .assert_see("Shopify");

    for status in [
        DeliveryStatus::Delivered,
        DeliveryStatus::Failed,
        DeliveryStatus::Retrying,
    ] {
        let found = Delivery::query().filter(Delivery::status.eq(status)).exists().await?;
        assert!(found, "no {status:?} delivery");
    }

    Ok(())
}

#[laravel::test]
async fn seeding_again_adds_nothing(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let before = counts().await?;

    app.seed(seeders::database).await;

    assert_eq!(counts().await?, before);

    Ok(())
}

#[laravel::test]
async fn the_demo_loads_again_to_the_same_install(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    app.seed(seeders::demo).await;
    let before = (counts().await?, Delivery::query().count().await?);

    app.seed(seeders::demo).await;

    assert_eq!((counts().await?, Delivery::query().count().await?), before);
    app.post("/login")
        .form([("email", seeders::EMAIL), ("password", seeders::PASSWORD)])
        .await
        .assert_authenticated();

    Ok(())
}

#[laravel::test]
async fn the_demo_has_one_app_down_and_nothing_that_reaches_anyone(app: Application) -> laravel::Result<()> {
    app.seed(seeders::demo).await;

    let down = Destination::query()
        .filter(Destination::alerted_at.is_not_null())
        .get()
        .await?;
    assert_eq!(
        down.iter().map(|app| app.url.clone()).collect::<Vec<_>>(),
        [seeders::orders_url()]
    );
    let held = Delivery::query()
        .filter(Delivery::destination_id.eq(down[0].id))
        .filter(Delivery::status.eq(DeliveryStatus::Retrying))
        .count()
        .await?;
    assert!(held > 0, "nothing held for the app that's down");

    for destination in Destination::all().await? {
        let host = url::Url::parse(&destination.url)?
            .host_str()
            .unwrap_or_default()
            .to_owned();
        assert!(
            host.ends_with(".example") || host == "orders.localhost",
            "{host} could be a real app"
        );
    }
    for alert in Alert::all().await? {
        assert!(
            alert.target.ends_with(".example") || alert.target.contains(".example/"),
            "{} could reach someone",
            alert.target
        );
    }

    let maya = User::first_where(User::email.eq(seeders::EMAIL))
        .await?
        .expect("the demo keeps the dev account");
    app.get("/alerts")
        .acting_as(&maya)
        .await
        .assert_ok()
        .assert_see("orders.localhost");

    Ok(())
}

async fn counts() -> laravel::Result<(u64, u64, u64)> {
    Ok((
        User::query().count().await?,
        Source::query().count().await?,
        Webhook::query().count().await?,
    ))
}
