use app::actions::webhooks;
use app::models::{Delivery, Source, User, Webhook};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn sources_can_be_created_with_a_receiving_url(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&user)
        .form([("name", "Stripe"), ("forward_url", "https://app.test/stripe")])
        .await
        .assert_redirect();

    let source = Source::first_where(Source::name.eq("Stripe")).await?.unwrap();
    assert_eq!(source.token.len(), 32);

    app.get("/sources")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Sources/Index")
        .first("sources", |item| {
            item.equals("name", "Stripe")
                .satisfies("receiving_url", |url: String| {
                    url.ends_with(&format!("/in/{}", source.token))
                })
                .etc()
        });

    Ok(())
}

#[laravel::test]
async fn a_forward_url_must_be_http(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&user)
        .form([("name", "Stripe"), ("forward_url", "not a url")])
        .await
        .assert_invalid(&["forward_url"]);

    app.assert_database_empty("sources").await;

    Ok(())
}

#[laravel::test]
async fn source_names_are_unique_ignoring_case(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stripe = create!(Source::factory() { name: "Stripe" }).await?;
    let github = create!(Source::factory() { name: "GitHub" }).await?;

    app.post("/sources")
        .acting_as(&user)
        .form([("name", "stripe"), ("forward_url", "https://app.test/stripe")])
        .await
        .assert_invalid(&["name"]);

    app.put(format!("/sources/{}", github.id))
        .acting_as(&user)
        .form([("name", "STRIPE")])
        .await
        .assert_invalid(&["name"]);

    app.put(format!("/sources/{}", stripe.id))
        .acting_as(&user)
        .form([("name", "stripe")])
        .await
        .assert_redirect();
    assert_eq!(Source::find(stripe.id).await?.unwrap().name, "stripe");

    Ok(())
}

#[laravel::test]
async fn sources_can_be_edited_and_deleted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([("name", "Renamed")])
        .await
        .assert_redirect();
    app.assert_database_has(
        "sources",
        json!({ "id": source.id.uuid(), "name": "Renamed", "token": source.token }),
    )
    .await;

    app.delete(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.assert_database_empty("sources").await;
    app.assert_database_empty("webhooks").await;

    Ok(())
}

#[laravel::test]
async fn a_source_lists_its_webhooks_with_their_status(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let other = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    webhooks::receive(&other, "POST", vec![], b"{}".to_vec()).await?;

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Sources/Show")
        .has_count("events", 1)
        .first("events", |event| {
            event
                .equals("id", webhook.id)
                .equals("status", "pending")
                .equals("size", 2)
                .etc()
        });

    Ok(())
}

#[laravel::test]
async fn a_webhook_shows_its_headers_body_and_attempts(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = webhooks::receive(
        &source,
        "POST",
        vec![("content-type".into(), "application/json".into())],
        br#"{"ok":true}"#.to_vec(),
    )
    .await?;

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Webhooks/Show")
        .equals("body", r#"{"ok":true}"#)
        .has_count("headers", 1)
        .has_count("deliveries", 1)
        .missing("webhook.body");

    Ok(())
}

#[laravel::test]
async fn the_resend_button_queues_the_webhook_again(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook: Webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let mut delivery = Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
        .await?
        .unwrap();
    laravel::model::update!(delivery {
        status: app::models::DeliveryStatus::Failed
    })
    .await?;

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 2).await;
    app.assert_database_has(
        "deliveries",
        json!({ "webhook_id": webhook.id.uuid(), "status": "pending" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn a_source_can_be_created_before_its_first_destination(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&user)
        .form([("name", "Stripe")])
        .await
        .assert_redirect();

    let stripe = Source::first_where(Source::name.eq("Stripe")).await?.unwrap();
    assert!(stripe.destinations().await?.is_empty());

    app.post("/sources")
        .acting_as(&user)
        .form([("name", "GitHub"), ("forward_url", "https://app.test/github")])
        .await
        .assert_redirect();

    let github = Source::first_where(Source::name.eq("GitHub")).await?.unwrap();
    let destinations = github.destinations().await?;
    assert_eq!(destinations.len(), 1);
    assert_eq!(destinations[0].url, "https://app.test/github");

    Ok(())
}

#[laravel::test]
async fn a_destination_is_added_from_its_source_and_lands_back_there(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stripe = create!(Source::factory() { name: "Stripe" }).await?;
    let github = Source::factory()
        .forwarding_to("https://app.test/github")
        .create()
        .await?;
    let shared = github.destinations().await?.remove(0);

    let tab = format!("/sources/{}/destinations", stripe.id);
    app.get(&tab)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Sources/Destinations/Index")
        .equals("source.name", "Stripe")
        .has_count("destinations", 0)
        .first("others", |other| other.equals("url", "https://app.test/github").etc());

    // Added from the source's page, it lands back there.
    let page = format!("/sources/{}", stripe.id);
    app.post(format!("/sources/{}/destinations", stripe.id))
        .acting_as(&user)
        .header("referer", &page)
        .form([("url", "https://app.test/stripe")])
        .await
        .assert_redirect_to(&page);

    app.post(format!("/sources/{}/connections", stripe.id))
        .acting_as(&user)
        .header("referer", &tab)
        .form([("destination_id", shared.id.to_string())])
        .await
        .assert_redirect_to(&tab);

    // Typing an address it already sends to doesn't make a second copy that gets every webhook twice.
    app.post(format!("/sources/{}/destinations", stripe.id))
        .acting_as(&user)
        .header("referer", &tab)
        .form([("url", "https://app.test/stripe")])
        .await
        .assert_invalid(&["url"]);

    let urls: Vec<String> = stripe
        .destinations()
        .await?
        .into_iter()
        .map(|destination| destination.url)
        .collect();
    assert_eq!(urls.len(), 2);
    assert!(urls.contains(&"https://app.test/stripe".to_owned()));
    assert!(urls.contains(&"https://app.test/github".to_owned()));

    app.get(&tab)
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("destinations", 2)
        .has_count("others", 0);

    Ok(())
}

#[laravel::test]
async fn everyone_sees_a_sources_destinations_but_only_admins_get_choices(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/stripe")
        .create()
        .await?;
    Source::factory()
        .forwarding_to("https://app.test/github")
        .create()
        .await?;

    app.get(format!("/sources/{}/destinations", source.id))
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("destinations", 1)
        .has_count("others", 0)
        .equals("receiving_url", json!(null));

    Ok(())
}

#[laravel::test]
async fn destinations_can_be_added_edited_and_disconnected(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&user)
        .form([("url", "not a url"), ("_form", "new-destination")])
        .await
        .assert_invalid_in("new-destination", &["url"]);

    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&user)
        .form([("url", "https://analytics.test/hook")])
        .await
        .assert_redirect();

    let destinations = source.destinations().await?;
    assert_eq!(destinations.len(), 2);
    let added = &destinations[1];

    app.put(format!("/sources/{}/destinations/{}", source.id, added.id))
        .acting_as(&user)
        .form([("url", "https://analytics.test/v2")])
        .await
        .assert_redirect();
    app.assert_database_has(
        "destinations",
        json!({ "id": added.id.uuid(), "url": "https://analytics.test/v2" }),
    )
    .await;

    app.delete(format!("/sources/{}/destinations/{}", source.id, added.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.delete(format!("/sources/{}/destinations/{}", source.id, destinations[0].id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert!(source.destinations().await?.is_empty());
    app.assert_database_count("destinations", 2).await;

    Ok(())
}

#[laravel::test]
async fn a_webhook_goes_to_every_destination_and_can_be_resent_to_one(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&user)
        .form([("url", "https://analytics.test/hook"), ("signing", "false")])
        .await
        .assert_redirect();
    let destinations = source.destinations().await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;

    for mut delivery in Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .get()
        .await?
    {
        let status = if delivery.destination_id == destinations[0].id {
            app::models::DeliveryStatus::Delivered
        } else {
            app::models::DeliveryStatus::Failed
        };
        laravel::model::update!(delivery { status: status }).await?;
    }

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .first("events", |event| {
            event
                .equals("status", "failed")
                .equals("destinations_count", 2)
                .equals("delivered_count", 1)
                .etc()
        });

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .form([("destination_id", destinations[1].id.to_string())])
        .await
        .assert_redirect();

    let resent = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .order_by(Delivery::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(resent.destination_id, destinations[1].id);
    app.assert_database_count("deliveries", 3).await;

    Ok(())
}

#[laravel::test]
async fn pages_know_when_unmissed_runs_outside_docker(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/sources")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("in_docker", false);

    Ok(())
}

fn app_in_docker() -> Application {
    app::testing::configure()
        .with_env("UNMISSED_IN_DOCKER", "true")
        .create()
}

#[laravel::test(app = app_in_docker)]
async fn pages_know_when_unmissed_runs_in_docker(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/sources")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("in_docker", true);

    Ok(())
}
