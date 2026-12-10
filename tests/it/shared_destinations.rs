use app::actions::alerts::{self, AlertMessage};
use app::actions::{deliveries, webhooks};
use app::models::{
    Alert, AlertKind, ApiToken, Connection, Delivery, DeliveryStatus, Destination, RatePer, Source, User,
};
use laravel::http::client;
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

/// Two sources sending to one app.
async fn sharing(url: &'static str) -> laravel::Result<(Source, Source, Destination)> {
    let stripe = create!(Source::factory() { name: "Stripe" }).await?;
    let github = create!(Source::factory() { name: "GitHub" }).await?;
    let destination = stripe.add_destination(url).await?;
    github.connect(&destination).await?;

    Ok((stripe, github, destination))
}

async fn receive(source: &Source, body: &str) -> laravel::Result<app::models::Webhook> {
    webhooks::receive(source, "POST", vec![], body.as_bytes().to_vec()).await
}

async fn deliveries_to(destination: &Destination) -> laravel::Result<u64> {
    Delivery::query()
        .filter(Delivery::destination_id.eq(destination.id))
        .count()
        .await
}

#[laravel::test]
async fn an_existing_destination_can_be_connected_to_another_source(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stripe = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let github = Source::factory()
        .forwarding_to("https://other.test/webhooks")
        .create()
        .await?;
    let shared = stripe.destinations().await?.remove(0);

    app.post(format!("/sources/{}/connections", github.id))
        .acting_as(&user)
        .form([("destination_id", shared.id.to_string())])
        .await
        .assert_redirect();

    assert_eq!(github.destinations().await?.len(), 2);
    app.assert_database_count("destinations", 2).await;

    receive(&stripe, "{}").await?;
    receive(&github, "{}").await?;
    assert_eq!(deliveries_to(&shared).await?, 2);

    app.post(format!("/sources/{}/connections", github.id))
        .acting_as(&user)
        .form([("destination_id", shared.id.to_string())])
        .await
        .assert_invalid(&["destination_id"]);

    Ok(())
}

#[laravel::test]
async fn each_source_has_its_own_filter_for_a_shared_destination(_app: Application) -> laravel::Result<()> {
    let (stripe, github, destination) = sharing("https://app.test/webhooks").await?;
    let mut connection = stripe.connections().await?.remove(0);
    update!(connection {
        filter_field: Some("type".to_owned()),
        filter_values: Some("invoice.*".to_owned()),
    })
    .await?;

    receive(&stripe, r#"{"type":"customer.created"}"#).await?;
    receive(&github, r#"{"type":"customer.created"}"#).await?;
    receive(&stripe, r#"{"type":"invoice.paid"}"#).await?;

    assert_eq!(deliveries_to(&destination).await?, 2);

    Ok(())
}

#[laravel::test]
async fn the_rate_limit_covers_every_source_sending_there(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let (stripe, github, mut destination) = sharing("https://app.test/webhooks").await?;
    update!(destination {
        rate_limit: Some(2),
        rate_limit_per: Some(RatePer::Second),
    })
    .await?;
    for _ in 0..3 {
        receive(&stripe, "{}").await?;
        receive(&github, "{}").await?;
    }

    assert_eq!(deliveries::claim(10).await?.len(), 2);
    assert_eq!(deliveries::claim(10).await?.len(), 0);

    app.travel(61.seconds());
    assert_eq!(deliveries::work(10, 1).await?, 2);
    assert_eq!(deliveries::work(10, 1).await?, 0);

    Ok(())
}

#[laravel::test]
async fn disconnecting_keeps_a_destination_other_sources_use(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (stripe, github, destination) = sharing("https://app.test/webhooks").await?;
    stripe.add_destination("https://backup.test/webhooks").await?;
    let delivered = receive(&stripe, "{}").await?;
    let mut sent = Delivery::query()
        .filter(Delivery::webhook_id.eq(delivered.id) & Delivery::destination_id.eq(destination.id))
        .first_or_fail()
        .await?;
    update!(sent {
        status: DeliveryStatus::Delivered
    })
    .await?;
    receive(&stripe, "{}").await?;
    receive(&github, "{}").await?;

    app.delete(format!("/sources/{}/destinations/{}", stripe.id, destination.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "Destination disconnected. Webhooks from Stripe stop going there.",
        );

    assert!(Destination::find(destination.id).await?.is_some());
    assert_eq!(stripe.destinations().await?.len(), 1);
    // Stripe's waiting webhook stops, its delivered one stays in the history, and GitHub's is untouched.
    assert_eq!(deliveries_to(&destination).await?, 2);
    assert_eq!(
        Delivery::query()
            .filter(Delivery::destination_id.eq(destination.id) & Delivery::status.eq(DeliveryStatus::Pending))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn a_disconnected_destination_keeps_its_history(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = create!(Source::factory() { name: "Stripe" }).await?;
    source.add_destination("https://app.test/webhooks").await?;
    let mut extra = source.add_destination("https://extra.test/webhooks").await?;
    let to_extra = async |body: &str| -> laravel::Result<Delivery> {
        let webhook = receive(&source, body).await?;
        Delivery::query()
            .filter(Delivery::webhook_id.eq(webhook.id) & Delivery::destination_id.eq(extra.id))
            .first_or_fail()
            .await
    };
    let mut sent = to_extra("{}").await?;
    update!(sent {
        status: DeliveryStatus::Delivered
    })
    .await?;
    let mut tried = to_extra("{}").await?;
    update!(tried {
        status: DeliveryStatus::Retrying,
        attempts_count: 2
    })
    .await?;
    let untried = to_extra("{}").await?;
    update!(extra {
        alerted_at: Some(laravel::now().timestamp())
    })
    .await?;

    app.delete(format!("/sources/{}/destinations/{}", source.id, extra.id))
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "Destination disconnected. Webhooks from Stripe stop going there.",
        );

    let extra = Destination::find_or_fail(extra.id).await?;
    assert!(extra.alerted_at.is_none());
    assert_eq!(deliveries_to(&extra).await?, 2);
    assert_eq!(Delivery::find_or_fail(tried.id).await?.status, DeliveryStatus::Failed);
    assert!(Delivery::find(untried.id).await?.is_none());

    app.post(format!("/sources/{}/connections", source.id))
        .acting_as(&user)
        .form([("destination_id", extra.id.to_string())])
        .await
        .assert_redirect();
    assert_eq!(source.destinations().await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn a_source_can_be_left_with_no_destinations(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);

    app.delete(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(source.destinations().await?.is_empty());
    let webhook = receive(&source, "{}").await?;
    assert!(
        !Delivery::query()
            .filter(Delivery::webhook_id.eq(webhook.id))
            .exists()
            .await?
    );
    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn only_a_destination_no_source_uses_can_be_deleted(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let used = source.destinations().await?.remove(0);
    let unused = source.add_destination("https://old.test/webhooks").await?;
    receive(&source, "{}").await?;
    Connection::query()
        .filter(Connection::destination_id.eq(unused.id))
        .first_or_fail()
        .await?
        .delete()
        .await?;

    app.delete(format!("/destinations/{}", used.id))
        .acting_as(&admin)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "A source still sends here. Disconnect it from that source's settings first.",
        );
    app.delete(format!("/destinations/{}", unused.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    assert!(Destination::find(used.id).await?.is_some());
    assert!(Destination::find(unused.id).await?.is_some());

    app.delete(format!("/destinations/{}", unused.id))
        .acting_as(&admin)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Destination deleted.");
    assert!(Destination::find(unused.id).await?.is_none());
    assert_eq!(deliveries_to(&unused).await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_destination_is_only_changed_through_a_source_that_sends_there(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stripe = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let github = Source::factory()
        .forwarding_to("https://other.test/webhooks")
        .create()
        .await?;
    let destination = stripe.destinations().await?.remove(0);

    app.put(format!("/sources/{}/destinations/{}", github.id, destination.id))
        .acting_as(&user)
        .form([("url", "https://evil.test/webhooks")])
        .await
        .assert_not_found();
    app.delete(format!("/sources/{}/destinations/{}", github.id, destination.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    assert_eq!(
        Destination::find_or_fail(destination.id).await?.url,
        "https://app.test/webhooks"
    );

    Ok(())
}

#[laravel::test]
async fn deleting_a_source_keeps_its_destinations(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (stripe, github, shared) = sharing("https://app.test/webhooks").await?;
    let own = stripe.add_destination("https://stripe-only.test/webhooks").await?;
    receive(&github, "{}").await?;

    app.delete(format!("/sources/{}", stripe.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(Destination::find(shared.id).await?.is_some());
    assert!(Destination::find(own.id).await?.is_some());
    assert_eq!(github.destinations().await?.len(), 1);
    assert_eq!(deliveries_to(&shared).await?, 1);

    Ok(())
}

#[laravel::test]
async fn deleting_a_source_ends_the_outage_where_nothing_else_sends(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (stripe, _github, shared) = sharing("https://app.test/webhooks").await?;
    let own = stripe.add_destination("https://stripe-only.test/webhooks").await?;
    let now = laravel::now().timestamp();
    laravel::db::query!("UPDATE destinations SET alerted_at = {now}")
        .statement()
        .await?;

    app.delete(format!("/sources/{}", stripe.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(Destination::find_or_fail(own.id).await?.alerted_at.is_none());
    // GitHub's webhooks are still held for it.
    assert!(Destination::find_or_fail(shared.id).await?.alerted_at.is_some());

    Ok(())
}

#[path = "../../database/migrations/2026_12_19_162320_end_outages_no_source_sends_to.rs"]
mod end_outages_no_source_sends_to;

#[laravel::test]
async fn outages_left_where_no_source_sends_end(_app: Application) -> laravel::Result<()> {
    let (stripe, _github, shared) = sharing("https://app.test/webhooks").await?;
    let own = stripe.add_destination("https://stripe-only.test/webhooks").await?;
    let now = laravel::now().timestamp();
    laravel::db::query!("UPDATE destinations SET alerted_at = {now}")
        .statement()
        .await?;
    laravel::db::query!("DELETE FROM connections WHERE source_id = {stripe.id}")
        .statement()
        .await?;

    laravel::db::transaction(async |tx| end_outages_no_source_sends_to::migrate(tx).await).await?;

    assert!(Destination::find_or_fail(own.id).await?.alerted_at.is_none());
    assert!(Destination::find_or_fail(shared.id).await?.alerted_at.is_some());

    Ok(())
}

#[laravel::test]
async fn the_destination_page_shows_every_source_and_their_deliveries(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let (stripe, github, destination) = sharing("https://app.test/webhooks").await?;
    receive(&stripe, r#"{"type":"invoice.paid"}"#).await?;
    receive(&github, "{}").await?;
    receive(&github, "{}").await?;

    app.get(format!("/destinations/{}", destination.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Destinations/Show")
        .scope("destination", |destination| {
            destination
                .equals("waiting", 3)
                .has_count("sources", 2)
                .etc()
                .first("sources", |source| {
                    source.equals("name", "GitHub").equals("waiting", 2).etc()
                })
        })
        .has_count("deliveries", 3)
        .first("deliveries", |delivery| {
            delivery
                .equals("source_name", "GitHub")
                .equals("status", "pending")
                .etc()
        });

    app.get("/destinations")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Destinations/Index")
        .has_count("destinations", 1)
        .first("destinations", |destination| {
            destination
                .equals("url", "https://app.test/webhooks")
                .equals(
                    "sources",
                    json!([
                        { "id": github.id, "name": "GitHub", "waiting": 2 },
                        { "id": stripe.id, "name": "Stripe", "waiting": 1 },
                    ]),
                )
                .etc()
        });

    Ok(())
}

#[laravel::test]
async fn the_destinations_tab_offers_destinations_this_source_doesnt_use_yet(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (stripe, _github, shared) = sharing("https://app.test/webhooks").await?;
    let other = create!(Source::factory() { name: "Polar" }).await?;
    let elsewhere = other.add_destination("https://polar.test/webhooks").await?;
    // Polar's own copy of Stripe's address isn't offered, since Stripe would send there twice.
    other.add_destination("https://app.test/webhooks").await?;

    app.get(format!("/sources/{}/destinations", stripe.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("destinations", 1)
        .first("destinations", |destination| {
            destination
                .equals("id", shared.id)
                .equals("shared_with", json!(["GitHub"]))
                .etc()
        })
        .equals(
            "others",
            json!([{ "id": elsewhere.id, "url": "https://polar.test/webhooks", "sources": ["Polar"] }]),
        );

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn a_down_alert_names_the_sources_with_webhooks_held(_app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    create!(Alert {
        name: "Ops",
        kind: AlertKind::Email,
        target: "ops@example.com"
    })
    .await?;
    let (stripe, github, destination) = sharing("https://app.test/webhooks").await?;
    create!(Source::factory() { name: "Polar" })
        .await?
        .connect(&destination)
        .await?;
    receive(&stripe, "{}").await?;
    receive(&github, "{}").await?;
    let mut delivery = Delivery::query().first().await?.unwrap();
    delivery.attempts_count = alerts::DOWN_AFTER_ATTEMPTS;

    alerts::failed(&destination, &delivery, "it answered 503").await?;

    mail.assert_sent_where::<AlertMessage>(|sent| {
        sent.text().is_some_and(|text| {
            text.contains("Webhooks from GitHub and Stripe are safe")
                && text.contains(&format!("/destinations/{}", destination.id))
        })
    });

    Ok(())
}

#[laravel::test]
async fn saving_one_source_leaves_settings_another_changed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (stripe, github, destination) = sharing("https://app.test/webhooks").await?;
    let save = |source: &Source, form: Vec<(&'static str, &'static str)>| {
        app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
            .acting_as(&user)
            .form(form)
    };

    save(
        &stripe,
        vec![
            ("url", "https://new.test/webhooks"),
            ("loaded_url", "https://app.test/webhooks"),
            ("rate_limit", "10"),
            ("loaded_rate_limit", ""),
        ],
    )
    .await
    .assert_redirect();
    // GitHub's page was opened before that, and only its filter changes.
    save(
        &github,
        vec![
            ("url", "https://app.test/webhooks"),
            ("loaded_url", "https://app.test/webhooks"),
            ("rate_limit", ""),
            ("loaded_rate_limit", ""),
            ("filter_field", "type"),
            ("filter_values", "push"),
        ],
    )
    .await
    .assert_redirect();

    let saved = Destination::find_or_fail(destination.id).await?;
    assert_eq!(saved.url, "https://new.test/webhooks");
    assert_eq!(saved.rate_limit, Some(10));
    assert_eq!(github.connections().await?[0].filter_values.as_deref(), Some("push"));

    Ok(())
}

#[laravel::test]
async fn a_resend_never_reaches_a_destination_the_source_left(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (stripe, _github, shared) = sharing("https://app.test/webhooks").await?;
    let own = stripe.add_destination("https://stripe-only.test/webhooks").await?;
    let mut connection = Connection::query()
        .filter(Connection::destination_id.eq(own.id))
        .first_or_fail()
        .await?;
    update!(connection {
        filter_field: Some("type".to_owned()),
        filter_values: Some("invoice.*".to_owned()),
    })
    .await?;
    let webhook = receive(&stripe, r#"{"type":"customer.created"}"#).await?;
    let mut sent = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .first_or_fail()
        .await?;
    update!(sent {
        status: DeliveryStatus::Delivered
    })
    .await?;

    app.delete(format!("/sources/{}/destinations/{}", stripe.id, shared.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(!webhooks::resend(&webhook, &[shared.id]).await?);
    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_not_found();
    assert_eq!(deliveries_to(&own).await?, 0);

    Ok(())
}

#[laravel::test]
async fn members_cant_connect_destinations(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let stripe = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let github = Source::factory()
        .forwarding_to("https://other.test/webhooks")
        .create()
        .await?;
    let shared = stripe.destinations().await?.remove(0);

    app.post(format!("/sources/{}/connections", github.id))
        .acting_as(&member)
        .form([("destination_id", shared.id.to_string())])
        .await
        .assert_forbidden();

    assert_eq!(Connection::query().count().await?, 2);

    Ok(())
}

async fn api_token(user: &User) -> laravel::Result<String> {
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: user.id,
        name: "My laptop",
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    Ok(token)
}

#[laravel::test]
async fn a_source_cant_connect_a_second_destination_at_the_same_address(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stripe = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let twin = create!(Destination {
        url: "https://app.test/webhooks"
    })
    .await?;

    app.post(format!("/sources/{}/connections", stripe.id))
        .acting_as(&user)
        .form([("destination_id", twin.id.to_string())])
        .await
        .assert_invalid(&["destination_id"]);
    app.post(format!("/api/v1/sources/{}/destinations", stripe.id))
        .token(&api_token(&user).await?)
        .json(json!({ "destination_id": twin.id }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.destination_id.0", "This source already sends there.");

    assert_eq!(stripe.destinations().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_shared_destination_cant_move_to_an_address_one_of_its_sources_sends_to(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (stripe, github, shared) = sharing("https://app.test/webhooks").await?;
    github.add_destination("https://other.test/webhooks").await?;
    let move_through = |source: &Source, url: &'static str| {
        app.put(format!("/sources/{}/destinations/{}", source.id, shared.id))
            .acting_as(&user)
            .form([("url", url)])
    };

    move_through(&github, "https://other.test/webhooks")
        .await
        .assert_invalid_messages(&[("url", "This source already sends there.")]);
    move_through(&stripe, "https://other.test/webhooks")
        .await
        .assert_invalid_messages(&[("url", "GitHub already sends there.")]);
    app.patch(format!("/api/v1/destinations/{}", shared.id))
        .token(&api_token(&user).await?)
        .json(json!({ "url": "https://other.test/webhooks" }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.url.0", "GitHub already sends there.");

    assert_eq!(
        Destination::find_or_fail(shared.id).await?.url,
        "https://app.test/webhooks"
    );
    move_through(&stripe, "https://new.test/webhooks")
        .await
        .assert_redirect();
    assert_eq!(
        Destination::find_or_fail(shared.id).await?.url,
        "https://new.test/webhooks"
    );

    Ok(())
}

fn app_with_mail() -> Application {
    app::testing::configure()
        .with_envs([("MAIL_MAILER", "resend"), ("RESEND_API_KEY", "re_test")])
        .create()
}
