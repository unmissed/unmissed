use app::actions::webhooks;
use app::models::{Source, User, Webhook};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_dashboard_opens_on_the_overview(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Overview")
        .has_count("sources", 0)
        .has_count("down", 0)
        .has_count("recent", 0);

    Ok(())
}

#[laravel::test]
async fn a_source_with_nowhere_to_send_shows_its_waiting_webhooks(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = create!(Source {
        name: "Stripe",
        token: Source::new_token(),
    })
    .await?;
    receive(&source).await?;

    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .first("sources", |item| {
            item.equals("name", "Stripe")
                .has_count("destinations", 0)
                .equals("webhooks_count", 1)
                .etc()
        })
        .has_count("recent", 1);

    Ok(())
}

#[laravel::test]
async fn the_latest_webhooks_come_from_every_source_newest_first(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stripe = Source::factory()
        .forwarding_to("https://app.test/stripe")
        .create()
        .await?;
    let github = Source::factory()
        .forwarding_to("https://app.test/github")
        .create()
        .await?;
    receive(&stripe).await?;
    app.travel(1.minutes());
    let newest = receive(&github).await?;

    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("recent", 2)
        .equals("recent.0.id", json!(newest.id))
        .equals("recent.0.source_id", json!(github.id));

    Ok(())
}

#[laravel::test]
async fn a_down_destination_is_named_by_its_host_alone(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/hooks/secret-path?key=secret")
        .create()
        .await?;
    receive(&source).await?;
    let now = laravel::now().timestamp();
    db::query!("UPDATE destinations SET alerted_at = {now}")
        .statement()
        .await?;

    let response = app.get("/").acting_as(&viewer).await;
    assert!(!response.text().contains("secret"));
    response
        .assert_inertia()
        .first("down", |destination| {
            destination.equals("host", "app.test").equals("held", 1).etc()
        })
        .equals("sources.0.receiving_url", json!(null));

    Ok(())
}

async fn receive(source: &Source) -> laravel::Result<Webhook> {
    webhooks::receive(source, "POST", vec![], b"{}".to_vec()).await
}
