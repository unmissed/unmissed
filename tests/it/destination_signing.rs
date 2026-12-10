use app::actions::actor::{Actor, Via};
use app::actions::destinations::{self, DestinationInput};
use app::actions::{deliveries, resends, webhooks};
use app::models::{
    ApiToken, AuditAction, AuditEntry, Delivery, DeliveryStatus, Destination, SignatureScheme, Source, StopReason,
    User, Webhook,
};
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::Sha256;

const BODY: &str = r#"{"type":"invoice.paid"}"#;
const STRIPE_SECRET: &str = "whsec_from_stripe";

async fn token_for(user: &User) -> laravel::Result<String> {
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: user.id,
        name: "My laptop",
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    Ok(token)
}

/// A Stripe source whose signing secret is saved, so its webhooks are checked.
async fn stripe_source() -> laravel::Result<Source> {
    let mut source = Source::factory().create().await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Stripe),
        signing_secret: Some(Source::seal(STRIPE_SECRET)?),
    })
    .await?;

    Ok(source)
}

fn stripe_signature(body: &str) -> String {
    let t = laravel::now().timestamp().as_second();
    let mut mac = Hmac::<Sha256>::new_from_slice(STRIPE_SECRET.as_bytes()).unwrap();
    mac.update(format!("{t}.{body}").as_bytes());

    format!("t={t},v1={}", hex::encode(mac.finalize().into_bytes()))
}

/// A webhook as Stripe sends it, with `signature` as its Stripe-Signature header.
async fn receive(source: &Source, signature: String) -> laravel::Result<Webhook> {
    webhooks::receive(
        source,
        "POST",
        vec![
            ("content-type".into(), "application/json".into()),
            ("stripe-signature".into(), signature),
            ("webhook-id".into(), "msg_from_the_sender".into()),
            ("x-request-id".into(), "req_123".into()),
        ],
        BODY.as_bytes().to_vec(),
    )
    .await
}

async fn add_destination(source: &Source, input: DestinationInput) -> laravel::Result<Destination> {
    let admin = User::factory().create().await?;

    destinations::create(&Actor::session(admin), input, Some(source)).await
}

fn input(url: &str) -> DestinationInput {
    DestinationInput {
        url: url.to_owned(),
        filter_on: None,
        filter_field: None,
        filter_values: None,
        rate_limit: None,
        rate_limit_per: None,
        signing: None,
        allow_unchecked: None,
        loaded_url: None,
        loaded_rate_limit: None,
        loaded_rate_limit_per: None,
    }
}

async fn reload(destination: &Destination) -> laravel::Result<Destination> {
    Destination::find_or_fail(destination.id).await
}

/// Checks a sent request the way an app using the official Standard Webhooks library would.
fn verify(secret: &str, request: &client::Request) -> bool {
    let mut headers = http::HeaderMap::new();
    for name in ["webhook-id", "webhook-timestamp", "webhook-signature"] {
        let Some(value) = request.header(name) else {
            return false;
        };
        headers.insert(name, value.parse().unwrap());
    }
    let sent_at: i64 = request.header("webhook-timestamp").unwrap().parse().unwrap();

    standardwebhooks::Webhook::new(secret)
        .unwrap()
        .verify_with_timestamp(request.body(), &headers, sent_at)
        .is_ok()
}

async fn deliveries_of(webhook: &Webhook) -> laravel::Result<Vec<Delivery>> {
    Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .get()
        .await
}

#[laravel::test]
async fn a_signed_delivery_passes_the_standard_webhooks_check_on_every_try(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", client::sequence().push(503).push(200));
    let source = stripe_source().await?;
    let destination = add_destination(&source, input("https://app.test/hooks")).await?;
    assert!(destination.signing);
    let secret = destination.secret().unwrap();
    assert!(secret.starts_with("whsec_"));
    let webhook = receive(&source, stripe_signature(BODY)).await?;
    assert!(webhook.verified);

    deliveries::work(10, 1).await?;
    app.travel(5.minutes());
    deliveries::work(10, 1).await?;

    let sent = http.sent();
    assert_eq!(sent.len(), 2);
    for request in &sent {
        assert!(verify(&secret, request), "{:?}", request.headers());
        assert!(!verify("whsec_c29tZXRoaW5nIGVsc2U=", request));
        assert_eq!(request.header("webhook-id"), Some(webhook.id.to_string().as_str()));
        assert_eq!(request.body(), BODY.as_bytes());
        assert_eq!(request.header("stripe-signature"), None);
        assert_eq!(request.header("x-request-id"), Some("req_123"));
        assert_eq!(
            request.header("x-unmissed-webhook-id"),
            Some(webhook.id.to_string().as_str())
        );
    }
    assert_ne!(sent[0].header("webhook-timestamp"), sent[1].header("webhook-timestamp"));
    assert_eq!(deliveries_of(&webhook).await?[0].status, DeliveryStatus::Delivered);

    Ok(())
}

#[laravel::test]
async fn without_signing_the_senders_own_headers_go_through(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = stripe_source().await?;
    // Made before signing existed, so it keeps today's behaviour.
    source.add_destination("https://app.test/hooks").await?;
    let signature = stripe_signature(BODY);
    receive(&source, signature.clone()).await?;

    deliveries::work(10, 1).await?;

    http.assert_sent(|request| {
        request.has_header("stripe-signature", &signature)
            && request.has_header("webhook-id", "msg_from_the_sender")
            && request.header("webhook-signature").is_none()
    });

    Ok(())
}

#[laravel::test]
async fn a_signing_destination_gets_only_checked_webhooks_unless_it_allows_others(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let admin = User::factory().create().await?;
    let token = token_for(&admin).await?;
    // No sender type, so nothing is checked.
    let source = Source::factory().create().await?;
    let destination = add_destination(&source, input("https://app.test/hooks")).await?;
    let webhook = receive(&source, "t=1,v1=00".into()).await?;
    assert!(!webhook.verified);
    assert!(deliveries_of(&webhook).await?.is_empty());

    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("destinations.0.refused", true);
    app.get(format!("/api/v1/webhooks/{}", webhook.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("destinations.0.refused", true);
    app.get(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("signatures_checked", false);
    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path("errors.destination_id.0", resends::REFUSED_EVERYWHERE);

    app.patch(format!("/api/v1/destinations/{}", destination.id))
        .token(&token)
        .json(json!({ "allow_unchecked": true }))
        .await
        .assert_ok()
        .assert_json_path("allow_unchecked", true)
        .assert_json_path("signing", true);
    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(&token)
        .await
        .assert_status(202);
    deliveries::work(10, 1).await?;

    let secret = reload(&destination).await?.secret().unwrap();
    http.assert_sent(|request| verify(&secret, request) && request.header("stripe-signature").is_none());

    Ok(())
}

#[laravel::test]
async fn a_failed_webhook_forwarded_anyway_skips_a_signing_destination(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("*", 200);
    let admin = User::factory().create().await?;
    let token = token_for(&admin).await?;
    let source = stripe_source().await?;
    let signing = add_destination(&source, input("https://app.test/hooks")).await?;
    let mut plain = input("https://legacy.test/hooks");
    plain.signing = Some(false);
    let legacy = add_destination(&source, plain).await?;
    let webhook = receive(&source, "t=1,v1=00".into()).await?;
    assert!(webhook.rejection.is_some());

    app.post(format!(
        "/api/v1/webhooks/{}/resends?destination={}",
        webhook.id, signing.id
    ))
    .token(&token)
    .await
    .assert_status(422)
    .assert_json_path("errors.destination_id.0", resends::REFUSED);

    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(&token)
        .await
        .assert_status(202)
        .assert_json_path("destination_ids", json!([legacy.id]));

    app.post(format!("/api/v1/resends?status=rejected&destination={}", signing.id))
        .token(&token)
        .await
        .assert_json_path("resent", 0);
    let queued: Vec<_> = deliveries_of(&webhook)
        .await?
        .into_iter()
        .map(|delivery| delivery.destination_id)
        .collect();
    assert_eq!(queued, vec![legacy.id]);

    Ok(())
}

#[laravel::test]
async fn turning_signing_on_stops_unchecked_webhooks_already_waiting(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let admin = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/hooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    let webhook = receive(&source, "t=1,v1=00".into()).await?;
    assert_eq!(deliveries_of(&webhook).await?.len(), 1);

    app.put(format!("/destinations/{}/signing", destination.id))
        .acting_as(&admin)
        .json(json!({ "signing": true, "allow_unchecked": false }))
        .await
        .assert_redirect();
    deliveries::work(10, 1).await?;

    http.assert_sent_count(0);
    let stopped = deliveries_of(&webhook).await?.remove(0);
    assert_eq!(stopped.status, DeliveryStatus::Failed);
    assert_eq!(stopped.stop_reason(), Some(StopReason::Unchecked));
    let entry = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::DestinationUpdated))
        .first_or_fail()
        .await?;
    assert_eq!(entry.changes[0].field, "signing");
    assert_eq!(entry.changes[0].from.as_deref(), Some("off"));
    assert_eq!(entry.changes[0].to.as_deref(), Some("on"));
    assert!(reload(&destination).await?.secret().is_some());

    Ok(())
}

#[laravel::test]
async fn a_rotated_secret_signs_alongside_the_new_one_for_a_day(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let source = stripe_source().await?;
    let destination = add_destination(&source, input("https://app.test/hooks")).await?;
    let old = destination.secret().unwrap();

    app.post(format!("/destinations/{}/secret", destination.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.post(format!("/destinations/{}/secret", destination.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let new = reload(&destination).await?.secret().unwrap();
    assert_ne!(old, new);

    receive(&source, stripe_signature(BODY)).await?;
    deliveries::work(10, 1).await?;
    let first = http.sent().remove(0);
    assert_eq!(first.header("webhook-signature").unwrap().split(' ').count(), 2);
    assert!(verify(&old, &first));
    assert!(verify(&new, &first));

    app.travel(25.hours());
    receive(&source, stripe_signature(BODY)).await?;
    deliveries::work(10, 1).await?;
    let later = http.sent().remove(1);
    assert!(verify(&new, &later));
    assert!(!verify(&old, &later));

    let rotated = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::DestinationSecretRotated))
        .first_or_fail()
        .await?;
    let logged = serde_json::to_string(&(rotated.sentence(), &rotated.details, &rotated.changes))?;
    assert!(!logged.contains(&old) && !logged.contains(&new), "{logged}");
    assert!(rotated.sentence().contains("rotated the signing secret"));

    Ok(())
}

#[laravel::test]
async fn only_an_admin_in_the_browser_sees_the_signing_secret(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let viewer = User::factory().viewer().create().await?;
    let token = token_for(&admin).await?;
    let source = stripe_source().await?;
    let destination = add_destination(&source, input("https://app.test/hooks")).await?;
    let secret = destination.secret().unwrap();

    let stored = reload(&destination).await?.signing_secret.unwrap();
    assert!(!stored.contains(&secret) && !stored.starts_with("whsec_"));

    app.get(format!("/destinations/{}", destination.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("signing_secret", secret.as_str());
    for user in [&member, &viewer] {
        app.get(format!("/destinations/{}", destination.id))
            .acting_as(user)
            .await
            .assert_inertia()
            .equals("signing_secret", Value::Null);
    }

    for path in [
        "/api/v1/destinations".to_owned(),
        format!("/api/v1/destinations/{}", destination.id),
        format!("/api/v1/sources/{}", source.id),
    ] {
        let response = app.get(&path).token(&token).await;
        response.assert_ok();
        assert!(!response.text().contains("whsec_"), "{path}");
    }
    app.get(format!("/api/v1/destinations/{}", destination.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("signing", true)
        .assert_json_path("allow_unchecked", false);

    // An API token can't rotate it either, since it would never see the new one.
    let api_token = create!(ApiToken {
        user_id: admin.id,
        name: "Agent",
        token_hash: ApiToken::hash(&ApiToken::new_token()),
    })
    .await?;
    let agent = Actor::new(
        admin.clone(),
        Via::ApiToken {
            id: api_token.id,
            name: api_token.name.clone(),
        },
    );
    assert!(destinations::rotate_secret(&agent, &destination).await.is_err());
    assert!(destinations::secret(&agent, &destination).is_none());
    assert_eq!(reload(&destination).await?.secret(), Some(secret));

    Ok(())
}

#[laravel::test]
async fn new_destinations_sign_and_existing_ones_dont_until_turned_on(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = token_for(&admin).await?;
    let existing = Source::factory()
        .forwarding_to("https://old.test/hooks")
        .create()
        .await?
        .destinations()
        .await?
        .remove(0);
    assert!(!existing.signing && existing.signing_secret.is_none());

    app.post("/api/v1/destinations")
        .token(&token)
        .json(json!({ "url": "https://new.test/hooks" }))
        .await
        .assert_status(201)
        .assert_json_path("signing", true)
        .assert_json_path("allow_unchecked", false);

    app.patch(format!("/api/v1/destinations/{}", existing.id))
        .token(&token)
        .json(json!({ "signing": true }))
        .await
        .assert_ok()
        .assert_json_path("signing", true);
    assert!(reload(&existing).await?.secret().is_some());

    Ok(())
}
