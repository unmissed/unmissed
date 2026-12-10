use app::actions::deliveries;
use app::models::{Alert, AlertKind, Delivery, DeliveryStatus, Destination, Invite, Source, User, Webhook};
use app::seeders;
use laravel::http::client;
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
        let host = match alert.kind {
            AlertKind::Email => domain(&alert.target).to_owned(),
            _ => url::Url::parse(&alert.target)?
                .host_str()
                .unwrap_or_default()
                .to_owned(),
        };
        assert!(host.ends_with(".example"), "{} could reach someone", alert.target);
    }
    let users = User::all().await?.into_iter().map(|user| user.email);
    let invites = Invite::all().await?.into_iter().map(|invite| invite.email);
    for email in users.chain(invites) {
        assert!(domain(&email).ends_with(".test"), "{email} could reach someone");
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

#[laravel::test]
async fn the_down_app_comes_back_when_it_answers_again(app: Application) -> laravel::Result<()> {
    app.seed(seeders::demo).await;
    let _http = client::fake()
        .with("orders.localhost*", 200)
        .with("fernbrook.example/*", 500);
    let orders = Destination::first_where(Destination::url.eq(seeders::orders_url()))
        .await?
        .expect("the demo has the orders app");

    assert!(deliveries::release_held(orders.id).await? > 0);
    deliveries::work(100, 4).await?;

    let held = Delivery::query()
        .filter(Delivery::destination_id.eq(orders.id))
        .filter(Delivery::status.eq(DeliveryStatus::Retrying))
        .count()
        .await?;
    assert_eq!(held, 0);
    let down = Destination::query()
        .filter(Destination::alerted_at.is_not_null())
        .count()
        .await?;
    assert_eq!(down, 0);

    Ok(())
}

fn domain(email: &str) -> &str {
    email.rsplit_once('@').map_or("", |(_, domain)| domain)
}

async fn counts() -> laravel::Result<(u64, u64, u64)> {
    Ok((
        User::query().count().await?,
        Source::query().count().await?,
        Webhook::query().count().await?,
    ))
}
