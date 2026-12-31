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
    let http = client::fake().with("app.test/*", 503);
    let admin = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/hooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    let tried = receive(&source, "t=1,v1=00".into()).await?;
    deliveries::work(10, 1).await?;
    let waiting = receive(&source, "t=1,v1=00".into()).await?;
    assert_eq!(deliveries_of(&waiting).await?.len(), 1);
    http.assert_sent_count(1);

    let signing = |on: bool| {
        app.put(format!("/destinations/{}/signing", destination.id))
            .acting_as(&admin)
            .json(json!({ "signing": on, "allow_unchecked": false }))
    };
    signing(true).await.assert_redirect();
    app.travel(5.minutes());
    deliveries::work(10, 1).await?;

    http.assert_sent_count(1);
    // Tried once already, so it keeps that try and says why there's no other.
    let stopped = deliveries_of(&tried).await?.remove(0);
    assert_eq!(stopped.status, DeliveryStatus::Failed);
    assert_eq!(stopped.stop_reason(), Some(StopReason::Unchecked));
    // Never tried, so it isn't a failure: the webhook's page says why it didn't go.
    assert!(deliveries_of(&waiting).await?.is_empty());
    app.get(format!("/webhooks/{}", waiting.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("destinations.0.refused", true);
    assert!(reload(&destination).await?.secret().is_some());

    let token = token_for(&admin).await?;
    let resend = format!("/api/v1/resends?status=failed&destination={}", destination.id);
    app.post(format!("{resend}&dry_run=true"))
        .token(&token)
        .await
        .assert_json_path(
            "message",
            "1 webhook matches. A resend sends it to this destination. But it won't go: its signature wasn't checked, and this destination takes only checked webhooks.",
        );
    app.post(&resend)
        .token(&token)
        .await
        .assert_json_path("resent", 0)
        .assert_json_path(
            "message",
            "Nothing to resend: none of these match a destination that takes them.",
        );

    signing(false).await.assert_redirect();
    let changes: Vec<_> = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::DestinationUpdated))
        .order_by(AuditEntry::id)
        .get()
        .await?
        .into_iter()
        .map(|entry| {
            let change = &entry.changes[0];
            (change.field.clone(), change.from.clone(), change.to.clone())
        })
        .collect();
    let change = |from: &str, to: &str| ("signing".to_owned(), Some(from.to_owned()), Some(to.to_owned()));
    assert_eq!(changes, vec![change("off", "on"), change("on", "off")]);

    Ok(())
}

#[laravel::test]
async fn sender_secrets_and_signatures_never_reach_a_signing_destination(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let supabase = create!(Source {
        name: "Supabase",
        token: Source::new_token(),
        signature_scheme: SignatureScheme::Supabase,
        signature_header: "X-Inbound",
        signing_secret: Source::seal("a-long-random-value")?,
        retention_days: 30,
    })
    .await?;
    let custom = create!(Source {
        name: "Custom",
        token: Source::new_token(),
        signature_scheme: SignatureScheme::Hmac,
        signature_header: "X-My-Signature",
        signing_secret: Source::seal("custom-hmac-secret")?,
        retention_days: 30,
    })
    .await?;
    add_destination(&supabase, input("https://app.test/supabase")).await?;
    add_destination(&custom, input("https://app.test/custom")).await?;
    let mut mac = Hmac::<Sha256>::new_from_slice(b"custom-hmac-secret").unwrap();
    mac.update(BODY.as_bytes());
    let custom_signature = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
    // Headers other senders sign with, which a sender might pass along too.
    let others = [
        ("x-hub-signature-256", "sha256=00"),
        ("x-hub-signature", "sha1=00"),
        ("x-slack-signature", "v0=00"),
        ("x-slack-request-timestamp", "1"),
        ("svix-id", "msg_1"),
        ("svix-timestamp", "1"),
        ("svix-signature", "v1,00"),
        ("x-shopify-hmac-sha256", "00"),
        ("x-signature", "00"),
        ("x-cal-signature-256", "00"),
        ("mercury-signature", "t=1,v1=00"),
    ];
    for (source, header, value) in [
        (&supabase, "x-inbound", "a-long-random-value".to_owned()),
        (&custom, "x-my-signature", custom_signature),
    ] {
        let mut headers = vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            (header.to_owned(), value),
        ];
        headers.extend(others.map(|(name, value)| (name.to_owned(), value.to_owned())));
        let webhook = webhooks::receive(source, "POST", headers, BODY.as_bytes().to_vec()).await?;
        assert!(webhook.verified, "{}", source.name);
    }

    deliveries::work(10, 1).await?;

    let sent = http.sent();
    assert_eq!(sent.len(), 2);
    for request in &sent {
        for name in ["x-inbound", "x-my-signature"]
            .into_iter()
            .chain(others.map(|(name, _)| name))
        {
            assert_eq!(request.header(name), None, "{name}");
        }
        assert!(request.header("webhook-signature").is_some());
        assert!(!format!("{:?}", request.headers()).contains("a-long-random-value"));
    }

    Ok(())
}

#[laravel::test]
async fn a_destination_added_with_a_new_source_signs_too(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = token_for(&admin).await?;

    let response = app
        .post("/api/v1/sources")
        .token(&token)
        .json(json!({ "name": "Stripe", "forward_url": "https://app.test/hooks" }))
        .await;
    response.assert_status(201);
    assert!(!response.text().contains("whsec_"));
    let destination = Destination::query().first_or_fail().await?;
    assert!(destination.signing && !destination.allow_unchecked);
    assert!(destination.secret().is_some());

    Ok(())
}

#[laravel::test]
async fn the_offer_to_send_earlier_webhooks_leaves_out_ones_no_destination_takes(
    app: Application,
) -> laravel::Result<()> {
    let _http = client::fake().with("app.test/*", 200);
    let admin = User::factory().create().await?;
    let source = Source::factory().create().await?;
    receive(&source, "t=1,v1=00".into()).await?;
    app.travel(1.minutes());
    let destination = add_destination(&source, input("https://app.test/hooks")).await?;
    let tab = format!("/sources/{}/destinations", source.id);

    app.get(&tab)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("backlog", 0);

    app.put(format!("/destinations/{}/signing", destination.id))
        .acting_as(&admin)
        .json(json!({ "signing": true, "allow_unchecked": true }))
        .await
        .assert_redirect();
    app.get(&tab)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("backlog", 1);

    Ok(())
}

#[laravel::test]
async fn connecting_a_signing_destination_to_an_unchecked_source_says_nothing_goes_there(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let destination = add_destination(&stripe_source().await?, input("https://app.test/hooks")).await?;
    let unchecked = Source::factory().create().await?;

    app.post(format!("/sources/{}/connections", unchecked.id))
        .acting_as(&admin)
        .form([("destination_id", destination.id.to_string())])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "Destination connected, but this source doesn't check signatures yet, so nothing goes there. Add its signing secret in Settings, or choose Send unchecked webhooks too.",
        );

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
async fn a_test_webhook_from_unmissed_counts_as_checked(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let member = User::factory().member().create().await?;
    let viewer = User::factory().viewer().create().await?;
    // No sender type yet, as on a first run.
    let source = Source::factory().create().await?;
    let destination = add_destination(&source, input("https://app.test/hooks")).await?;
    let send = format!("/sources/{}/test-webhooks", source.id);

    app.post(&send).acting_as(&viewer).await.assert_forbidden();
    app.post(&send)
        .acting_as(&member)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", "Test webhook sent. It shows up below.");
    deliveries::work(10, 1).await?;

    let webhook = Webhook::query().first_or_fail().await?;
    assert!(webhook.verified && webhook.rejection.is_none());
    let sent = http.sent().remove(0);
    assert!(verify(&reload(&destination).await?.secret().unwrap(), &sent));
    let body: Value = serde_json::from_slice(sent.body())?;
    assert_eq!(body["type"], "unmissed.test");
    let entry = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::TestWebhookSent))
        .first_or_fail()
        .await?;
    assert!(entry.sentence().contains("sent test webhook"), "{}", entry.sentence());

    // A second test is a webhook of its own, not a duplicate of the first.
    app.post(&send).acting_as(&member).await.assert_redirect();
    deliveries::work(10, 1).await?;
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn rotating_again_within_the_day_stops_the_oldest_secret_at_once(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let admin = User::factory().create().await?;
    let source = stripe_source().await?;
    let destination = add_destination(&source, input("https://app.test/hooks")).await?;
    let first = destination.secret().unwrap();
    let rotate = async || {
        app.post(format!("/destinations/{}/secret", destination.id))
            .acting_as(&admin)
            .await
            .assert_redirect();
        reload(&destination)
            .await
            .map(|destination| destination.secret().unwrap())
    };
    let start = laravel::now().timestamp();
    let second = rotate().await?;
    app.travel_to(start.plus(1.hours()));
    let third = rotate().await?;
    assert!(first != second && second != third);

    receive(&source, stripe_signature(BODY)).await?;
    deliveries::work(10, 1).await?;
    let sent = http.sent().remove(0);
    assert!(!verify(&first, &sent));
    assert!(verify(&second, &sent));
    assert!(verify(&third, &sent));

    // The second secret gets a full day from the second rotation.
    app.travel_to(start.plus(24.hours()).plus(30.minutes()));
    receive(&source, stripe_signature(BODY)).await?;
    deliveries::work(10, 1).await?;
    assert!(verify(&second, &http.sent().remove(1)));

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
