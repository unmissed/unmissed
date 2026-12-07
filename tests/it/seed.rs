use app::models::{Delivery, DeliveryStatus, Source, User, Webhook};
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

async fn counts() -> laravel::Result<(u64, u64, u64)> {
    Ok((
        User::query().count().await?,
        Source::query().count().await?,
        Webhook::query().count().await?,
    ))
}
