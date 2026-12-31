use app::actions::deliveries;
use app::actions::signatures::{
    CAL_COM_NO_SECRET, MISMATCH, MISSING, SECRET_HEADER_MISMATCH, SECRET_HEADER_MISSING, STALE, UNREADABLE,
};
use app::models::{Delivery, DeliveryAttempt, Role, SignatureScheme, Source, User, Webhook};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use sha2::Sha256;

const BODY: &str = r#"{"type":"invoice.paid"}"#;

#[laravel::test]
async fn a_correctly_signed_stripe_webhook_is_forwarded(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::Stripe, "whsec_test").await?;
    let t = now();
    let signature = hex::encode(sign(b"whsec_test", format!("{t}.{BODY}")));

    app.post(format!("/in/{}", source.token))
        .header("stripe-signature", format!("t={t},v1=deadbeef,v1={signature}"))
        .body(BODY)
        .await
        .assert_ok();

    let webhook = latest_webhook(&source).await?;
    assert_eq!(webhook.rejection, None);
    app.assert_database_count("deliveries", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_tampered_webhook_is_kept_but_not_forwarded(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::Stripe, "whsec_test").await?;
    let t = now();
    let signature = hex::encode(sign(b"whsec_test", format!("{t}.{BODY}")));

    app.post(format!("/in/{}", source.token))
        .header("stripe-signature", format!("t={t},v1={signature}"))
        .body(r#"{"type":"invoice.paid","amount":1}"#)
        .await
        .assert_unauthorized()
        .assert_json_path("error", MISMATCH);

    let webhook = latest_webhook(&source).await?;
    assert_eq!(webhook.rejection.as_deref(), Some(MISMATCH));
    app.assert_database_empty("deliveries").await;

    Ok(())
}

#[laravel::test]
async fn an_old_stripe_signature_is_rejected(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::Stripe, "whsec_test").await?;
    let t = now() - 600;
    let signature = hex::encode(sign(b"whsec_test", format!("{t}.{BODY}")));

    app.post(format!("/in/{}", source.token))
        .header("stripe-signature", format!("t={t},v1={signature}"))
        .body(BODY)
        .await
        .assert_unauthorized();

    assert_eq!(latest_webhook(&source).await?.rejection.as_deref(), Some(STALE));

    Ok(())
}

#[laravel::test]
async fn a_missing_signature_is_rejected(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::Github, "secret").await?;

    app.post(format!("/in/{}", source.token))
        .body(BODY)
        .await
        .assert_unauthorized();

    assert_eq!(latest_webhook(&source).await?.rejection.as_deref(), Some(MISSING));

    Ok(())
}

#[laravel::test]
async fn github_shopify_and_slack_signatures_are_checked(app: Application) -> laravel::Result<()> {
    let github = signed_source(SignatureScheme::Github, "gh-secret").await?;
    app.post(format!("/in/{}", github.token))
        .header(
            "x-hub-signature-256",
            format!("sha256={}", hex::encode(sign(b"gh-secret", BODY))),
        )
        .body(BODY)
        .await
        .assert_ok();
    app.post(format!("/in/{}", github.token))
        .header(
            "x-hub-signature-256",
            format!("sha256={}", hex::encode(sign(b"wrong", BODY))),
        )
        .body(BODY)
        .await
        .assert_unauthorized();

    let shopify = signed_source(SignatureScheme::Shopify, "shop-secret").await?;
    app.post(format!("/in/{}", shopify.token))
        .header("x-shopify-hmac-sha256", BASE64.encode(sign(b"shop-secret", BODY)))
        .body(BODY)
        .await
        .assert_ok();

    let slack = signed_source(SignatureScheme::Slack, "slack-secret").await?;
    let t = now();
    app.post(format!("/in/{}", slack.token))
        .header("x-slack-request-timestamp", t.to_string())
        .header(
            "x-slack-signature",
            format!("v0={}", hex::encode(sign(b"slack-secret", format!("v0:{t}:{BODY}")))),
        )
        .body(BODY)
        .await
        .assert_ok();

    app.assert_database_count("deliveries", 3).await;

    Ok(())
}

#[laravel::test]
async fn standard_webhooks_signatures_are_checked(app: Application) -> laravel::Result<()> {
    let key = b"a-32-byte-standard-webhooks-key!";
    let secret = format!("whsec_{}", BASE64.encode(key));
    let source = signed_source(SignatureScheme::StandardWebhooks, &secret).await?;
    let t = now();
    let signature = BASE64.encode(sign(key, format!("msg_1.{t}.{BODY}")));

    app.post(format!("/in/{}", source.token))
        .header("webhook-id", "msg_1")
        .header("webhook-timestamp", t.to_string())
        .header("webhook-signature", format!("v1,bm90LWl0 v1,{signature}"))
        .body(BODY)
        .await
        .assert_ok();

    app.post(format!("/in/{}", source.token))
        .header("svix-id", "msg_1")
        .header("svix-timestamp", t.to_string())
        .header("svix-signature", format!("v1,{signature}"))
        .body(BODY)
        .await
        .assert_ok();

    app.post(format!("/in/{}", source.token))
        .header("webhook-id", "msg_2")
        .header("webhook-timestamp", t.to_string())
        .header("webhook-signature", format!("v1,{signature}"))
        .body(BODY)
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn a_custom_hmac_header_accepts_hex_or_base64(app: Application) -> laravel::Result<()> {
    let mut source = signed_source(SignatureScheme::Hmac, "custom").await?;
    update!(source {
        signature_header: Some("X-Signature".to_owned())
    })
    .await?;
    let digest = sign(b"custom", BODY);

    for value in [
        hex::encode(&digest),
        format!("sha256={}", hex::encode(&digest)),
        BASE64.encode(&digest),
    ] {
        app.post(format!("/in/{}", source.token))
            .header("x-signature", value)
            .body(BODY)
            .await
            .assert_ok();
    }

    app.post(format!("/in/{}", source.token))
        .header("x-signature", hex::encode(sign(b"other", BODY)))
        .body(BODY)
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn a_rejected_webhook_can_be_forwarded_anyway(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = signed_source(SignatureScheme::Github, "secret").await?;

    app.post(format!("/in/{}", source.token))
        .body(BODY)
        .await
        .assert_unauthorized();
    let webhook = latest_webhook(&source).await?;

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .first("events", |event| {
            event
                .equals("rejection", MISSING)
                .equals("status", serde_json::Value::Null)
                .etc()
        });

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(
        Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
            .await?
            .is_some()
    );

    Ok(())
}

#[laravel::test]
async fn a_stripe_source_can_be_created_before_stripe_shows_its_secret(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&user)
        .form([
            ("name", "Stripe"),
            ("forward_url", "https://app.test/stripe"),
            ("signature_scheme", "stripe"),
            ("signing_secret", ""),
        ])
        .follow_redirects()
        .await
        .assert_inertia()
        .component("Sources/Show")
        .equals("signatures_unchecked", true)
        .flash(
            "toast",
            "Source created. Give Stripe the receiving URL, then paste its signing secret here.",
        );

    let source = Source::first_where(Source::name.eq("Stripe")).await?.unwrap();
    assert_eq!(source.signature_scheme, Some(SignatureScheme::Stripe));
    assert!(source.signing_secret.is_none());

    Ok(())
}

#[laravel::test]
async fn webhooks_get_through_until_the_secret_is_added(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Stripe)
    })
    .await?;

    app.post(format!("/in/{}", source.token)).body(BODY).await.assert_ok();
    assert_eq!(latest_webhook(&source).await?.rejection, None);
    app.assert_database_count("deliveries", 1).await;

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([
            ("name", source.name.as_str()),
            ("signature_scheme", "stripe"),
            ("signing_secret", "whsec_test"),
        ])
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("signatures_unchecked", false)
        .flash("toast", "Signing secret saved. Fake webhooks are now blocked.");

    app.post(format!("/in/{}", source.token))
        .body(BODY)
        .await
        .assert_unauthorized();
    assert_eq!(latest_webhook(&source).await?.rejection.as_deref(), Some(MISSING));

    let t = now();
    app.post(format!("/in/{}", source.token))
        .header(
            "stripe-signature",
            format!("t={t},v1={}", hex::encode(sign(b"whsec_wrong", format!("{t}.{BODY}")))),
        )
        .body(BODY)
        .await
        .assert_unauthorized();
    assert_eq!(latest_webhook(&source).await?.rejection.as_deref(), Some(MISMATCH));

    app.assert_database_count("deliveries", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_signing_secret_is_kept_and_encrypted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let fields = |secret: &'static str| {
        [
            ("name", "Stripe"),
            ("forward_url", "https://app.test/stripe"),
            ("signature_scheme", "stripe"),
            ("signing_secret", secret),
        ]
    };

    app.post("/sources")
        .acting_as(&user)
        .form(fields("whsec_first"))
        .await
        .assert_redirect();

    let source = Source::first_where(Source::name.eq("Stripe")).await?.unwrap();
    assert_eq!(source.secret().readable().as_deref(), Some("whsec_first"));
    app.assert_database_missing("sources", serde_json::json!({ "signing_secret": "whsec_first" }))
        .await;

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form(fields(""))
        .await
        .assert_redirect();

    let source = Source::find_or_fail(source.id).await?;
    assert_eq!(source.secret().readable().as_deref(), Some("whsec_first"));

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([
            ("name", "Stripe"),
            ("forward_url", "https://app.test/stripe"),
            ("signature_scheme", ""),
            ("signing_secret", ""),
        ])
        .await
        .assert_redirect();

    let source = Source::find_or_fail(source.id).await?;
    assert_eq!(source.signature_scheme, None);
    assert!(source.signing_secret.is_none());

    Ok(())
}

#[laravel::test]
async fn switching_senders_drops_the_old_secret(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let github = signed_source(SignatureScheme::Github, "gh-secret").await?;

    app.put(format!("/sources/{}", github.id))
        .acting_as(&user)
        .form([
            ("name", github.name.as_str()),
            ("signature_scheme", "stripe"),
            ("signing_secret", ""),
        ])
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("signatures_unchecked", true)
        .flash(
            "toast",
            "Source saved. Paste Stripe's signing secret to block fake webhooks.",
        );

    assert!(Source::find_or_fail(github.id).await?.signing_secret.is_none());
    app.post(format!("/in/{}", github.token))
        .header("stripe-signature", "t=1,v1=00")
        .body(BODY)
        .await
        .assert_ok();
    assert_eq!(latest_webhook(&github).await?.rejection, None);

    let mut unreadable = signed_source(SignatureScheme::Github, "gh-secret").await?;
    update!(unreadable {
        signing_secret: Some(FOREIGN_SECRET.to_owned()),
    })
    .await?;

    app.put(format!("/sources/{}", unreadable.id))
        .acting_as(&user)
        .form([("name", unreadable.name.as_str()), ("signature_scheme", "stripe")])
        .await
        .assert_redirect();

    assert!(Source::find_or_fail(unreadable.id).await?.signatures_unchecked());

    Ok(())
}

#[laravel::test]
async fn only_the_start_of_a_secret_is_turned_away(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let message = "That's only the start of the secret. Paste the whole thing.";

    app.post("/sources")
        .acting_as(&user)
        .form([
            ("name", "Stripe"),
            ("forward_url", "https://app.test/stripe"),
            ("signature_scheme", "stripe"),
            ("signing_secret", "whsec_"),
        ])
        .await
        .assert_invalid_messages(&[("signing_secret", message)]);
    app.assert_database_empty("sources").await;

    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::StandardWebhooks)
    })
    .await?;

    app.put(format!("/sources/{}", source.id))
        .acting_as(&user)
        .form([
            ("name", source.name.as_str()),
            ("signature_scheme", "standard_webhooks"),
            ("signing_secret", " whsec_ "),
        ])
        .await
        .assert_invalid_messages(&[("signing_secret", message)]);
    assert!(Source::find_or_fail(source.id).await?.signatures_unchecked());

    Ok(())
}

/// A secret this server can't decrypt, as after a restore without the app key.
const FOREIGN_SECRET: &str = "eyJpdiI6IkFBQUFBQUFBQUFBQUFBQUEiLCJ2YWx1ZSI6IkFBQUEiLCJtYWMiOiIwMCJ9";

#[laravel::test]
async fn a_secret_this_server_cant_read_keeps_rejecting_until_entered_again(app: Application) -> laravel::Result<()> {
    let admin = create!(User::factory() { role: Role::Admin }).await?;
    let mut source = signed_source(SignatureScheme::Github, "whsec_test").await?;
    update!(source {
        signing_secret: Some(FOREIGN_SECRET.to_owned()),
    })
    .await?;

    app.post(format!("/in/{}", source.token))
        .header("x-hub-signature-256", github_signature("whsec_test", BODY))
        .body(BODY)
        .await
        .assert_status(401);
    assert_eq!(latest_webhook(&source).await?.rejection.as_deref(), Some(UNREADABLE));

    for path in ["/sources".to_owned(), format!("/sources/{}", source.id)] {
        app.get(path).acting_as(&admin).await.assert_ok();
    }
    app.get(format!("/sources/{}/edit", source.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("unreadable_secret", true)
        .equals("has_signing_secret", false);

    let form = [("name", source.name.as_str()), ("signature_scheme", "github")];
    app.put(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .form(form)
        .await
        .assert_redirect();
    app.get(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("signatures_unchecked", false);
    app.post(format!("/in/{}", source.token))
        .header("x-hub-signature-256", github_signature("whsec_test", BODY))
        .body(BODY)
        .await
        .assert_status(401);
    assert_eq!(latest_webhook(&source).await?.rejection.as_deref(), Some(UNREADABLE));

    app.put(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .form(
            form.iter()
                .copied()
                .chain([("signing_secret", "whsec_new")])
                .collect::<Vec<_>>(),
        )
        .await
        .assert_redirect();

    app.post(format!("/in/{}", source.token))
        .header("x-hub-signature-256", github_signature("whsec_new", BODY))
        .body(BODY)
        .await
        .assert_ok();

    Ok(())
}

fn github_signature(secret: &str, body: &str) -> String {
    format!("sha256={}", hex::encode(sign(secret.as_bytes(), body)))
}

async fn signed_source(scheme: SignatureScheme, secret: &str) -> laravel::Result<Source> {
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    update!(source {
        signature_scheme: Some(scheme),
        signing_secret: Some(Source::seal(secret)?),
    })
    .await?;

    Ok(source)
}

async fn latest_webhook(source: &Source) -> laravel::Result<Webhook> {
    Ok(Webhook::query()
        .filter(Webhook::source_id.eq(source.id))
        .order_by(Webhook::id.desc())
        .first()
        .await?
        .unwrap())
}

fn sign(key: &[u8], message: impl AsRef<[u8]>) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).unwrap();
    mac.update(message.as_ref());
    mac.finalize().into_bytes().to_vec()
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

#[laravel::test]
async fn a_standard_webhooks_secret_without_a_key_rejects_everything(app: Application) -> laravel::Result<()> {
    let empty = signed_source(SignatureScheme::StandardWebhooks, "whsec_").await?;
    let t = now();
    app.post(format!("/in/{}", empty.token))
        .header("webhook-id", "msg_1")
        .header("webhook-timestamp", t.to_string())
        .header(
            "webhook-signature",
            format!("v1,{}", BASE64.encode(sign(b"", format!("msg_1.{t}.{BODY}")))),
        )
        .body(BODY)
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn slack_url_verification_gets_its_challenge_back(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::Slack, "slack-secret").await?;
    let body =
        r#"{"token":"x","challenge":"3eZbrw1aBm2rZgRNFdxV2595E9CY3gmdALWMmHkvFXO7tYXAYM8P","type":"url_verification"}"#;
    let t = now();
    let signature = hex::encode(sign(b"slack-secret", format!("v0:{t}:{body}")));

    app.post(format!("/in/{}", source.token))
        .header("x-slack-request-timestamp", t.to_string())
        .header("x-slack-signature", format!("v0={signature}"))
        .body(body)
        .await
        .assert_ok()
        .assert_json_path("challenge", "3eZbrw1aBm2rZgRNFdxV2595E9CY3gmdALWMmHkvFXO7tYXAYM8P");

    app.assert_database_empty("webhooks").await;

    app.post(format!("/in/{}", source.token))
        .header("x-slack-request-timestamp", t.to_string())
        .header("x-slack-signature", "v0=00")
        .body(body)
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn a_failed_form_does_not_keep_the_secret_in_the_session(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/sources")
        .acting_as(&user)
        .form([
            ("name", "Stripe"),
            ("forward_url", "not a url"),
            ("signature_scheme", "stripe"),
            ("signing_secret", "whsec_secret"),
        ])
        .await
        .assert_invalid(&["forward_url"])
        .assert_session_has_input("name", "Stripe")
        .assert_session_missing_input("signing_secret");

    Ok(())
}

/// Posts a webhook and returns the rejection it was saved with, if any.
async fn rejection(app: &Application, source: &Source, headers: &[(&str, String)]) -> laravel::Result<Option<String>> {
    let mut request = app.post(format!("/in/{}", source.token)).body(BODY);
    for (name, value) in headers {
        request = request.header(name, value.clone());
    }
    request.await;

    Ok(latest_webhook(source).await?.rejection)
}

fn standard_webhooks_headers(prefix: &str, key: &[u8], id: &str) -> Vec<(String, String)> {
    let t = now();
    let signature = BASE64.encode(sign(key, format!("{id}.{t}.{BODY}")));

    vec![
        (format!("{prefix}-id"), id.to_owned()),
        (format!("{prefix}-timestamp"), t.to_string()),
        (format!("{prefix}-signature"), format!("v1,{signature}")),
    ]
}

fn borrowed(headers: &[(String, String)]) -> Vec<(&str, String)> {
    headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect()
}

#[laravel::test]
async fn clerk_resend_and_dodo_payments_signatures_are_checked(app: Application) -> laravel::Result<()> {
    let key = b"a-32-byte-standard-webhooks-key!";
    let secret = format!("whsec_{}", BASE64.encode(key));

    for (scheme, prefix) in [
        (SignatureScheme::Clerk, "svix"),
        (SignatureScheme::Resend, "svix"),
        (SignatureScheme::DodoPayments, "webhook"),
    ] {
        let source = signed_source(scheme, &secret).await?;

        let good = standard_webhooks_headers(prefix, key, "msg_1");
        assert_eq!(rejection(&app, &source, &borrowed(&good)).await?, None, "{scheme:?}");

        let wrong = standard_webhooks_headers(prefix, b"another-32-byte-key-for-signing!", "msg_2");
        assert_eq!(
            rejection(&app, &source, &borrowed(&wrong)).await?.as_deref(),
            Some(MISMATCH),
            "{scheme:?}"
        );

        assert_eq!(
            rejection(&app, &source, &[]).await?.as_deref(),
            Some(MISSING),
            "{scheme:?}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn polar_signs_with_its_secret_as_text_or_as_standard_webhooks(app: Application) -> laravel::Result<()> {
    let key = b"a-32-byte-standard-webhooks-key!";

    // Older Polar secrets sign with the whole text, whsec_ and all.
    let older = "whsec_polar-text-secret";
    let source = signed_source(SignatureScheme::Polar, older).await?;
    let good = standard_webhooks_headers("webhook", older.as_bytes(), "msg_1");
    assert_eq!(rejection(&app, &source, &borrowed(&good)).await?, None);

    // Newer ones are plain Standard Webhooks.
    let newer = format!("whsec_{}", BASE64.encode(key));
    let source = signed_source(SignatureScheme::Polar, &newer).await?;
    let good = standard_webhooks_headers("webhook", key, "msg_2");
    assert_eq!(rejection(&app, &source, &borrowed(&good)).await?, None);

    let wrong = standard_webhooks_headers("webhook", b"whsec_another-secret", "msg_3");
    assert_eq!(
        rejection(&app, &source, &borrowed(&wrong)).await?.as_deref(),
        Some(MISMATCH)
    );
    assert_eq!(rejection(&app, &source, &[]).await?.as_deref(), Some(MISSING));

    let t = now() - 600;
    let stale = [
        ("webhook-id", "msg_4".to_owned()),
        ("webhook-timestamp", t.to_string()),
        (
            "webhook-signature",
            format!("v1,{}", BASE64.encode(sign(key, format!("msg_4.{t}.{BODY}")))),
        ),
    ];
    assert_eq!(rejection(&app, &source, &stale).await?.as_deref(), Some(STALE));

    Ok(())
}

#[laravel::test]
async fn lemon_squeezy_signatures_are_checked(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::LemonSqueezy, "lemon-secret").await?;
    let signature = |secret: &[u8]| hex::encode(sign(secret, BODY));

    assert_eq!(
        rejection(&app, &source, &[("x-signature", signature(b"lemon-secret"))]).await?,
        None
    );
    assert_eq!(
        rejection(&app, &source, &[("x-signature", signature(b"wrong"))])
            .await?
            .as_deref(),
        Some(MISMATCH)
    );
    assert_eq!(rejection(&app, &source, &[]).await?.as_deref(), Some(MISSING));

    Ok(())
}

#[laravel::test]
async fn cal_com_signatures_are_checked(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::CalCom, "cal-secret").await?;
    let signature = |secret: &[u8]| hex::encode(sign(secret, BODY));

    assert_eq!(
        rejection(&app, &source, &[("x-cal-signature-256", signature(b"cal-secret"))]).await?,
        None
    );
    assert_eq!(
        rejection(&app, &source, &[("x-cal-signature-256", signature(b"wrong"))])
            .await?
            .as_deref(),
        Some(MISMATCH)
    );
    assert_eq!(rejection(&app, &source, &[]).await?.as_deref(), Some(MISSING));
    assert_eq!(
        rejection(
            &app,
            &source,
            &[("x-cal-signature-256", "no-secret-provided".to_owned())]
        )
        .await?
        .as_deref(),
        Some(CAL_COM_NO_SECRET)
    );

    Ok(())
}

#[laravel::test]
async fn mercury_signatures_are_checked(app: Application) -> laravel::Result<()> {
    let source = signed_source(SignatureScheme::Mercury, "mercury-secret").await?;
    let header = |secret: &[u8], t: i64, body: &str| {
        (
            "mercury-signature",
            format!("t={t},v1={}", hex::encode(sign(secret, format!("{t}.{body}")))),
        )
    };
    let t = now();

    assert_eq!(
        rejection(&app, &source, &[header(b"mercury-secret", t, BODY)]).await?,
        None
    );
    assert_eq!(
        rejection(&app, &source, &[header(b"wrong", t, BODY)]).await?.as_deref(),
        Some(MISMATCH)
    );
    assert_eq!(
        rejection(&app, &source, &[header(b"mercury-secret", t, r#"{"type":"changed"}"#)])
            .await?
            .as_deref(),
        Some(MISMATCH)
    );
    assert_eq!(
        rejection(&app, &source, &[header(b"mercury-secret", t - 600, BODY)])
            .await?
            .as_deref(),
        Some(STALE)
    );
    assert_eq!(rejection(&app, &source, &[]).await?.as_deref(), Some(MISSING));
    // Stripe's header doesn't stand in for Mercury's.
    assert_eq!(
        rejection(
            &app,
            &source,
            &[("stripe-signature", header(b"mercury-secret", t, BODY).1)]
        )
        .await?
        .as_deref(),
        Some(MISSING)
    );

    Ok(())
}

#[laravel::test]
async fn supabase_checks_the_secret_header(app: Application) -> laravel::Result<()> {
    let mut source = signed_source(SignatureScheme::Supabase, "a-long-random-value").await?;
    update!(source {
        signature_header: Some("x-webhook-secret".to_owned())
    })
    .await?;

    assert_eq!(
        rejection(&app, &source, &[("X-Webhook-Secret", "a-long-random-value".to_owned())]).await?,
        None
    );
    for wrong in ["a-long-random-valu", "a-long-random-value2", ""] {
        assert_eq!(
            rejection(&app, &source, &[("x-webhook-secret", wrong.to_owned())])
                .await?
                .as_deref(),
            Some(SECRET_HEADER_MISMATCH),
            "{wrong:?}"
        );
    }
    assert_eq!(
        rejection(&app, &source, &[("authorization", "a-long-random-value".to_owned())])
            .await?
            .as_deref(),
        Some(SECRET_HEADER_MISSING)
    );

    Ok(())
}

#[laravel::test]
async fn a_supabase_source_needs_a_header_name(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let fields = |header: &'static str| {
        [
            ("name", "Supabase"),
            ("forward_url", "https://app.test/supabase"),
            ("signature_scheme", "supabase"),
            ("signing_secret", "a-long-random-value"),
            ("signature_header", header),
        ]
    };

    app.post("/sources")
        .acting_as(&user)
        .form(fields(""))
        .await
        .assert_invalid_messages(&[("signature_header", "Enter a header name, like x-webhook-secret.")]);

    app.post("/sources")
        .acting_as(&user)
        .form(fields("x-webhook-secret"))
        .await
        .assert_redirect();

    let source = Source::first_where(Source::name.eq("Supabase")).await?.unwrap();
    assert_eq!(source.signature_scheme, Some(SignatureScheme::Supabase));
    assert_eq!(source.signature_header.as_deref(), Some("x-webhook-secret"));
    assert_eq!(
        rejection(&app, &source, &[("x-webhook-secret", "a-long-random-value".to_owned())]).await?,
        None
    );

    Ok(())
}

#[laravel::test]
async fn a_supabase_secret_is_hidden_on_the_webhook_but_still_forwarded(app: Application) -> laravel::Result<()> {
    let secret = "a-long-random-value";
    let http = client::fake().with("app.test/*", format!("Got x-webhook-secret: {secret}"));
    let user = User::factory().create().await?;
    let mut source = signed_source(SignatureScheme::Supabase, secret).await?;
    update!(source {
        signature_header: Some("x-webhook-secret".to_owned())
    })
    .await?;

    // A header still sent under an old name holds the secret too.
    app.post(format!("/in/{}", source.token))
        .header("X-Webhook-Secret", secret)
        .header("x-old-secret", secret)
        .body(BODY)
        .await
        .assert_ok();
    let accepted = latest_webhook(&source).await?;

    app.post(format!("/in/{}", source.token))
        .header("x-webhook-secret", "a-forged-value")
        .body(BODY)
        .await
        .assert_unauthorized();
    let forged = latest_webhook(&source).await?;

    for webhook in [&accepted, &forged] {
        let headers = serde_json::to_string(&webhook.headers)?;
        assert!(
            !headers.contains(secret) && !headers.contains("a-forged-value"),
            "{headers}"
        );
    }
    assert!(
        accepted
            .header_pairs()
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("x-webhook-secret") && value == "hidden")
    );

    app.post(format!("/webhooks/{}/resends", forged.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    deliveries::work(10, 1).await?;

    let sent_for = |webhook: &Webhook, value: &str| {
        let (id, value) = (webhook.id.to_string(), value.to_owned());
        move |request: &client::Request| {
            request.has_header("x-unmissed-webhook-id", &id) && request.has_header("x-webhook-secret", &value)
        }
    };
    http.assert_sent(sent_for(&accepted, secret));
    http.assert_sent(sent_for(&forged, "hidden"));
    http.assert_not_sent(sent_for(&forged, secret));

    // The app echoed the secret back, and that's not shown to the team either.
    let delivery = Delivery::first_where(Delivery::webhook_id.eq(accepted.id))
        .await?
        .unwrap();
    let attempt = DeliveryAttempt::first_where(DeliveryAttempt::delivery_id.eq(delivery.id))
        .await?
        .unwrap();
    assert_eq!(attempt.response_body.as_deref(), Some("Got x-webhook-secret: hidden"));

    Ok(())
}

#[laravel::test]
async fn an_echoed_signature_under_a_custom_header_is_hidden(app: Application) -> laravel::Result<()> {
    let signature = hex::encode(sign(b"custom", BODY));
    let _http = client::fake().with("app.test/*", format!("Got x-verify: {signature}"));
    let mut source = signed_source(SignatureScheme::Hmac, "custom").await?;
    update!(source {
        signature_header: Some("X-Verify".to_owned())
    })
    .await?;

    app.post(format!("/in/{}", source.token))
        .header("x-verify", &signature)
        .body(BODY)
        .await
        .assert_ok();
    deliveries::work(10, 1).await?;

    let attempt = DeliveryAttempt::query().first_or_fail().await?;
    assert_eq!(attempt.response_body.as_deref(), Some("Got x-verify: hidden"));

    Ok(())
}

#[laravel::test]
async fn content_type_cant_be_the_signature_header(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let message = "Content-Type can't be used here. Choose another header, like X-Signature.";

    for (scheme, header) in [("supabase", "Content-Type"), ("hmac", "content-type")] {
        app.post("/sources")
            .acting_as(&user)
            .form([
                ("name", "Inbound"),
                ("forward_url", "https://app.test/inbound"),
                ("signature_scheme", scheme),
                ("signing_secret", "a-long-random-value"),
                ("signature_header", header),
            ])
            .await
            .assert_invalid_messages(&[("signature_header", message)]);
    }
    app.assert_database_empty("sources").await;

    Ok(())
}

#[laravel::test]
async fn a_supabase_source_needs_a_secret(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let message = "Enter a secret. Make up a long random value.";

    app.post("/sources")
        .acting_as(&user)
        .form([
            ("name", "Supabase"),
            ("forward_url", "https://app.test/supabase"),
            ("signature_scheme", "supabase"),
            ("signing_secret", ""),
            ("signature_header", "x-webhook-secret"),
        ])
        .await
        .assert_invalid_messages(&[("signing_secret", message)]);
    app.assert_database_empty("sources").await;

    let github = signed_source(SignatureScheme::Github, "gh-secret").await?;
    app.put(format!("/sources/{}", github.id))
        .acting_as(&user)
        .form([
            ("name", github.name.as_str()),
            ("signature_scheme", "supabase"),
            ("signature_header", "x-webhook-secret"),
        ])
        .await
        .assert_invalid_messages(&[("signing_secret", message)]);

    let mut supabase = signed_source(SignatureScheme::Supabase, "a-long-random-value").await?;
    update!(supabase {
        signature_header: Some("x-webhook-secret".to_owned())
    })
    .await?;
    app.put(format!("/sources/{}", supabase.id))
        .acting_as(&user)
        .form([
            ("name", supabase.name.as_str()),
            ("signature_scheme", "supabase"),
            ("signature_header", "x-webhook-secret"),
        ])
        .await
        .assert_redirect();
    assert_eq!(
        Source::find_or_fail(supabase.id).await?.secret().readable().as_deref(),
        Some("a-long-random-value")
    );

    Ok(())
}
