use app::actions::webhooks;
use app::models::{DedupeBy, FilterOn, SignatureScheme, Source, User, Webhook};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

async fn source_deduping(by: DedupeBy, on: Option<FilterOn>, field: Option<&str>) -> laravel::Result<Source> {
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    update!(source {
        dedupe_by: Some(by),
        dedupe_on: on,
        dedupe_field: field.map(str::to_owned),
    })
    .await?;

    Ok(source)
}

async fn receive(source: &Source, headers: Vec<(String, String)>, body: &str) -> laravel::Result<Webhook> {
    webhooks::receive(source, "POST", headers, body.as_bytes().to_vec()).await
}

#[laravel::test]
async fn an_exact_copy_is_kept_but_not_sent_again(app: Application) -> laravel::Result<()> {
    let source = source_deduping(DedupeBy::Content, None, None).await?;

    app.post(format!("/in/{}", source.token))
        .body(r#"{"id":"evt_1"}"#)
        .await
        .assert_ok()
        .assert_json_path("received", true);
    app.post(format!("/in/{}", source.token))
        .body(r#"{"id":"evt_1"}"#)
        .await
        .assert_ok()
        .assert_json_path("duplicate", true);
    app.post(format!("/in/{}", source.token))
        .body(r#"{"id":"evt_2"}"#)
        .await
        .assert_ok();

    let webhooks = Webhook::query().order_by(Webhook::id).get().await?;
    assert_eq!(webhooks[1].duplicate_of, Some(webhooks[0].id));
    assert_eq!(webhooks[2].duplicate_of, None);
    app.assert_database_count("deliveries", 2).await;

    Ok(())
}

#[laravel::test]
async fn copies_are_matched_by_event_id_in_the_body_or_a_header(_app: Application) -> laravel::Result<()> {
    let stripe = source_deduping(DedupeBy::Id, Some(FilterOn::Body), Some("id")).await?;
    let first = receive(&stripe, vec![], r#"{"id":"evt_1","attempt":1}"#).await?;
    let again = receive(&stripe, vec![], r#"{"id":"evt_1","attempt":2}"#).await?;
    let other = receive(&stripe, vec![], r#"{"id":"evt_2"}"#).await?;
    let no_id = receive(&stripe, vec![], r#"{"object":"event"}"#).await?;
    let no_id_again = receive(&stripe, vec![], r#"{"object":"event"}"#).await?;

    assert_eq!(again.duplicate_of, Some(first.id));
    assert_eq!(other.duplicate_of, None);
    assert_eq!(no_id.duplicate_of, None);
    assert_eq!(no_id_again.duplicate_of, None);

    let github = source_deduping(DedupeBy::Id, Some(FilterOn::Header), Some("X-GitHub-Delivery")).await?;
    let delivery = |id: &str| vec![("x-github-delivery".to_owned(), id.to_owned())];
    let first = receive(&github, delivery("abc"), "{}").await?;
    let again = receive(&github, delivery("abc"), r#"{"changed":true}"#).await?;
    let elsewhere = receive(&stripe, vec![], r#"{"id":"abc"}"#).await?;

    assert_eq!(again.duplicate_of, Some(first.id));
    assert_eq!(elsewhere.duplicate_of, None);

    Ok(())
}

#[laravel::test]
async fn copies_older_than_a_week_are_sent_again(app: Application) -> laravel::Result<()> {
    let source = source_deduping(DedupeBy::Content, None, None).await?;
    receive(&source, vec![], "same").await?;

    app.travel(8.days());
    let later = receive(&source, vec![], "same").await?;

    assert_eq!(later.duplicate_of, None);

    Ok(())
}

#[laravel::test]
async fn a_rejected_webhook_is_not_treated_as_the_original(_app: Application) -> laravel::Result<()> {
    let mut source = source_deduping(DedupeBy::Content, None, None).await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;

    let forged = receive(&source, vec![], "{}").await?;
    assert!(forged.rejection.is_some());

    let signature = format!("sha256={}", hex::encode(hmac_sha256(b"secret", b"{}")));
    let signed = receive(&source, vec![("x-hub-signature-256".to_owned(), signature)], "{}").await?;
    assert_eq!(signed.rejection, None);
    assert_eq!(signed.duplicate_of, None);

    Ok(())
}

#[laravel::test]
async fn deduplication_is_set_on_the_source_form(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([("name", "Stripe"), ("dedupe_by", "id"), ("dedupe_field", "")])
        .await
        .assert_invalid(&["dedupe_field"]);

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([
            ("name", "Stripe"),
            ("dedupe_by", "id"),
            ("dedupe_on", "body"),
            ("dedupe_field", "id"),
        ])
        .await
        .assert_redirect();

    let saved = Source::find_or_fail(source.id).await?;
    assert_eq!(saved.dedupe_by, Some(DedupeBy::Id));
    assert_eq!(saved.dedupe_field.as_deref(), Some("id"));

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([
            ("name", "Stripe"),
            ("dedupe_by", "content"),
            ("dedupe_on", "body"),
            ("dedupe_field", "id"),
        ])
        .await
        .assert_redirect();

    let saved = Source::find_or_fail(source.id).await?;
    assert_eq!(saved.dedupe_by, Some(DedupeBy::Content));
    assert_eq!(saved.dedupe_field, None);

    let first = receive(&saved, vec![], "x").await?;
    receive(&saved, vec![], "x").await?;

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .first("events", |event| event.equals("duplicate_of", first.id).etc());

    Ok(())
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, KeyInit, Mac};

    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(key).unwrap();
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

#[laravel::test]
async fn sending_a_duplicate_anyway_respects_filters(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = source_deduping(DedupeBy::Content, None, None).await?;
    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&user)
        .form([
            ("_form", "new-destination"),
            ("url", "https://app.test/analytics"),
            ("filter_on", "body"),
            ("filter_field", "type"),
            ("filter_values", "invoice.*"),
        ])
        .await
        .assert_redirect();

    receive(&source, vec![], r#"{"type":"customer.created"}"#).await?;
    let copy = receive(&source, vec![], r#"{"type":"customer.created"}"#).await?;
    assert!(copy.duplicate_of.is_some());

    app.post(format!("/webhooks/{}/resends", copy.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 2).await;
    app.assert_database_has("deliveries", json!({ "webhook_id": copy.id.uuid() }))
        .await;

    Ok(())
}

#[laravel::test]
async fn blank_event_ids_never_count_as_copies(_app: Application) -> laravel::Result<()> {
    let source = source_deduping(DedupeBy::Id, Some(FilterOn::Body), Some("id")).await?;
    receive(&source, vec![], r#"{"id":"  "}"#).await?;
    let again = receive(&source, vec![], r#"{"id":"  "}"#).await?;

    assert_eq!(again.duplicate_of, None);

    Ok(())
}

#[laravel::test]
async fn svix_headers_are_read_for_standard_webhook_ids(_app: Application) -> laravel::Result<()> {
    let source = source_deduping(DedupeBy::Id, Some(FilterOn::Header), Some("webhook-id")).await?;
    let svix = || vec![("svix-id".to_owned(), "msg_1".to_owned())];
    let first = receive(&source, svix(), "{}").await?;
    let again = receive(&source, svix(), "{}").await?;

    assert_eq!(again.duplicate_of, Some(first.id));

    Ok(())
}

#[laravel::test]
async fn changing_where_the_id_is_read_starts_fresh(_app: Application) -> laravel::Result<()> {
    let mut source = source_deduping(DedupeBy::Id, Some(FilterOn::Body), Some("id")).await?;
    receive(&source, vec![], r#"{"id":"42"}"#).await?;

    update!(source {
        dedupe_on: Some(FilterOn::Header),
        dedupe_field: Some("x-event-id".to_owned()),
    })
    .await?;
    let later = receive(&source, vec![("x-event-id".to_owned(), "42".to_owned())], "{}").await?;

    assert_eq!(later.duplicate_of, None);

    Ok(())
}
