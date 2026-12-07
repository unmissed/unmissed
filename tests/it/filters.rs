use app::actions::webhooks;
use app::models::{Connection, Delivery, Destination, FilterOn, Source, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

async fn connection_with_filter(
    source: &Source,
    on: FilterOn,
    field: &str,
    values: &str,
) -> laravel::Result<Connection> {
    let mut connection = source.connections().await?.remove(0);

    update!(connection {
        filter_on: Some(on),
        filter_field: Some(field.to_owned()),
        filter_values: Some(values.to_owned()),
    })
    .await?;

    Ok(connection)
}

async fn filtered_destination(source: &Source, url: &str) -> laravel::Result<Destination> {
    let destination = create!(Destination { url: url }).await?;
    create!(Connection {
        source_id: source.id,
        destination_id: destination.id,
        filter_on: Some(FilterOn::Body),
        filter_field: Some("type".to_owned()),
        filter_values: Some("invoice.*".to_owned()),
    })
    .await?;

    Ok(destination)
}

async fn deliveries_for(body: &str, source: &Source, headers: Vec<(String, String)>) -> laravel::Result<usize> {
    let webhook = webhooks::receive(source, "POST", headers, body.as_bytes().to_vec()).await?;

    Ok(Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .count()
        .await? as usize)
}

#[laravel::test]
async fn a_body_filter_sends_only_matching_webhooks(_app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    connection_with_filter(&source, FilterOn::Body, "type", "invoice.*\n!invoice.upcoming").await?;

    assert_eq!(deliveries_for(r#"{"type":"invoice.paid"}"#, &source, vec![]).await?, 1);
    assert_eq!(
        deliveries_for(r#"{"type":"invoice.upcoming"}"#, &source, vec![]).await?,
        0
    );
    assert_eq!(
        deliveries_for(r#"{"type":"customer.created"}"#, &source, vec![]).await?,
        0
    );
    assert_eq!(deliveries_for("not json", &source, vec![]).await?, 0);

    Ok(())
}

#[laravel::test]
async fn nested_fields_numbers_and_headers_can_be_matched(_app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let mut connection = connection_with_filter(&source, FilterOn::Body, "data.items.0.amount", "42, 43").await?;

    assert_eq!(
        deliveries_for(r#"{"data":{"items":[{"amount":42}]}}"#, &source, vec![]).await?,
        1
    );
    assert_eq!(
        deliveries_for(r#"{"data":{"items":[{"amount":7}]}}"#, &source, vec![]).await?,
        0
    );

    update!(connection {
        filter_on: Some(FilterOn::Header),
        filter_field: Some("X-GitHub-Event".to_owned()),
        filter_values: Some("push".to_owned()),
    })
    .await?;

    let push = vec![("x-github-event".to_owned(), "push".to_owned())];
    let issue = vec![("x-github-event".to_owned(), "issues".to_owned())];
    assert_eq!(deliveries_for("{}", &source, push).await?, 1);
    assert_eq!(deliveries_for("{}", &source, issue).await?, 0);

    Ok(())
}

#[laravel::test]
async fn each_destination_has_its_own_filter(_app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    filtered_destination(&source, "https://billing.test/hook").await?;

    assert_eq!(deliveries_for(r#"{"type":"invoice.paid"}"#, &source, vec![]).await?, 2);
    assert_eq!(
        deliveries_for(r#"{"type":"customer.created"}"#, &source, vec![]).await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn filters_are_saved_from_the_destination_form(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);

    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&user)
        .form([
            ("url", "https://app.test/webhooks"),
            ("filter_on", "body"),
            ("filter_field", "type"),
            ("filter_values", ", ,"),
        ])
        .await
        .assert_invalid(&["filter_values"]);

    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&user)
        .form([
            ("url", "https://app.test/webhooks"),
            ("filter_on", "body"),
            ("filter_field", "type"),
            ("filter_values", "!"),
        ])
        .await
        .assert_invalid(&["filter_values"]);

    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&user)
        .form([
            ("url", "https://app.test/webhooks"),
            ("filter_on", "body"),
            ("filter_field", ""),
            ("filter_values", "invoice.*"),
        ])
        .await
        .assert_invalid(&["filter_field"]);

    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&user)
        .form([
            ("url", "https://app.test/webhooks"),
            ("filter_on", "body"),
            ("filter_field", "type"),
            ("filter_values", "invoice.*"),
        ])
        .await
        .assert_redirect();

    let saved = source.connections().await?.remove(0);
    assert_eq!(saved.filter_field.as_deref(), Some("type"));
    assert_eq!(saved.filter_values.as_deref(), Some("invoice.*"));

    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&user)
        .form([
            ("url", "https://app.test/webhooks"),
            ("filter_on", "body"),
            ("filter_field", "type"),
            ("filter_values", ""),
        ])
        .await
        .assert_redirect();

    let cleared = source.connections().await?.remove(0);
    assert_eq!(cleared.filter_on, None);
    assert_eq!(cleared.filter_field, None);

    Ok(())
}

#[laravel::test]
async fn a_filtered_webhook_can_be_sent_anyway(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let connection = connection_with_filter(&source, FilterOn::Body, "type", "invoice.*").await?;
    let webhook = webhooks::receive(&source, "POST", vec![], br#"{"type":"customer.created"}"#.to_vec()).await?;

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("deliveries", 0)
        .first("destinations", |item| item.equals("matches", false).etc());

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .form([("destination_id", connection.destination_id.to_string())])
        .await
        .assert_redirect();

    app.assert_database_has(
        "deliveries",
        json!({ "webhook_id": webhook.id.uuid(), "destination_id": connection.destination_id.uuid() }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn exclusions_alone_send_everything_else(_app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    connection_with_filter(&source, FilterOn::Body, "type", " !ping , !test.* ").await?;

    assert_eq!(deliveries_for(r#"{"type":"push"}"#, &source, vec![]).await?, 1);
    assert_eq!(deliveries_for(r#"{"type":"ping"}"#, &source, vec![]).await?, 0);
    assert_eq!(deliveries_for(r#"{"type":"test.one"}"#, &source, vec![]).await?, 0);

    Ok(())
}

#[laravel::test]
async fn resending_to_all_keeps_to_destinations_the_webhook_matched(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    filtered_destination(&source, "https://billing.test/hook").await?;
    let webhook = webhooks::receive(&source, "POST", vec![], br#"{"type":"customer.created"}"#.to_vec()).await?;

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 1).await;

    Ok(())
}
