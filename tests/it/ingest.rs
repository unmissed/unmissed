use app::actions::deliveries;
use app::models::{Delivery, DeliveryStatus, SignatureScheme, Source, Webhook};
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::model::update;
use laravel::testing::prelude::*;
use sha2::Sha256;

#[laravel::test]
async fn a_webhook_is_stored_exactly_as_sent(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let body = r#"{"type":"invoice.paid",  "amount": 4200}"#;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .header("stripe-signature", "t=1,v1=abc")
        .body(body)
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.body, body.as_bytes());
    assert_eq!(webhook.method, "POST");
    assert_eq!(webhook.content_type.as_deref(), Some("application/json"));
    assert_eq!(webhook.size, body.len() as i64);
    assert!(
        webhook
            .header_pairs()
            .contains(&("stripe-signature".into(), "t=1,v1=abc".into()))
    );

    let delivery = Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
        .await?
        .unwrap();
    assert_eq!(delivery.status, DeliveryStatus::Pending);

    Ok(())
}

#[laravel::test]
async fn a_long_content_type_is_kept_and_forwarded_whole(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let content_type = format!(
        r#"application/json; profile="https://schemas.test/{}""#,
        "v".repeat(300)
    );

    app.post(format!("/in/{}", source.token))
        .header("content-type", &content_type)
        .body(r#"{"type":"invoice.paid"}"#)
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.content_type.as_deref(), Some(content_type.as_str()));

    deliveries::work(10, 1).await?;
    http.assert_sent(|request| request.has_header("content-type", &content_type));

    Ok(())
}

#[laravel::test]
async fn put_and_patch_webhooks_are_accepted(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let url = format!("/in/{}", source.token);

    app.put(&url).body("a=1").await.assert_ok();
    app.patch(&url).body("a=2").await.assert_ok();

    app.assert_database_count("webhooks", 2).await;

    Ok(())
}

#[laravel::test]
async fn an_unknown_token_is_not_found(app: Application) {
    app.post("/in/not-a-real-token").body("{}").await.assert_not_found();

    app.assert_database_empty("webhooks").await;
}

#[laravel::test]
async fn the_receiving_url_needs_no_session_or_csrf_token(app: Application) -> laravel::Result<()> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("event=ping")
        .await
        .assert_ok();

    Ok(())
}

const MULTIPART: &str = "multipart/form-data; boundary=xYzZY";

fn multipart_body() -> Vec<u8> {
    let mut body = b"--xYzZY\r\nContent-Disposition: form-data; name=\"to\"\r\n\r\norders@shop.test\r\n".to_vec();
    body.extend_from_slice(
        b"--xYzZY\r\nContent-Disposition: form-data; name=\"attachment1\"; filename=\"label.png\"\r\nContent-Type: image/png\r\n\r\n",
    );
    body.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x00, 0xff, 0x10, b'\r', b'\n']);
    body.extend_from_slice(b"\r\n--xYzZY--\r\n");
    body
}

#[laravel::test]
async fn a_multipart_webhook_is_checked_and_forwarded_byte_for_byte(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let mut source = Source::factory()
        .forwarding_to("https://app.test/inbound")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("inbound-secret")?),
    })
    .await?;
    // A `_method` field must not change the method the sender used...
    let mut body = b"--xYzZY\r\nContent-Disposition: form-data; name=\"_method\"\r\n\r\nPATCH\r\n".to_vec();
    body.extend(multipart_body());
    let mut mac = Hmac::<Sha256>::new_from_slice(b"inbound-secret").unwrap();
    mac.update(&body);
    let signature = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

    app.post(format!("/in/{}", source.token))
        .header("content-type", MULTIPART)
        .header("x-hub-signature-256", &signature)
        .body(body.clone())
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.body, body);
    assert_eq!(webhook.method, "POST");
    assert_eq!(webhook.rejection, None);
    assert_eq!(webhook.content_type.as_deref(), Some(MULTIPART));

    deliveries::work(10, 1).await?;
    http.assert_sent(|request| {
        request.url() == "https://app.test/inbound"
            && request.method() == laravel::http::Method::POST
            && request.body() == body.as_slice()
            && request.has_header("content-type", MULTIPART)
    });

    app.post(format!("/in/{}", source.token))
        .header("content-type", MULTIPART)
        .header("x-hub-signature-256", "sha256=00")
        .body(body)
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn a_mixed_case_quoted_boundary_is_kept_as_sent(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let source = Source::factory()
        .forwarding_to("https://app.test/inbound")
        .create()
        .await?;
    let content_type = "Multipart/Form-Data; Boundary=\"x YzZY\"";
    let body =
        b"--x YzZY\r\nContent-Disposition: form-data; name=\"to\"\r\n\r\norders@shop.test\r\n--x YzZY--\r\n".to_vec();

    app.post(format!("/in/{}", source.token))
        .header("content-type", content_type)
        .body(body.clone())
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.body, body);
    assert_eq!(webhook.content_type.as_deref(), Some(content_type));

    deliveries::work(10, 1).await?;
    http.assert_sent(|request| request.body() == body.as_slice() && request.has_header("content-type", content_type));

    Ok(())
}

#[laravel::test]
async fn a_multipart_body_over_laravels_2_mb_default_is_accepted(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let mut body = b"--xYzZY\r\nContent-Disposition: form-data; name=\"file\"; filename=\"scan.pdf\"\r\n\r\n".to_vec();
    body.resize(body.len() + 3 * 1024 * 1024, b'a');
    body.extend_from_slice(b"\r\n--xYzZY--\r\n");

    app.post(format!("/in/{}", source.token))
        .header("content-type", MULTIPART)
        .body(body.clone())
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.body.len(), body.len());

    Ok(())
}

#[laravel::test]
async fn a_multipart_body_over_25_mb_is_refused(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let mut body = b"--xYzZY\r\nContent-Disposition: form-data; name=\"file\"; filename=\"big.bin\"\r\n\r\n".to_vec();
    body.resize(body.len() + 26 * 1024 * 1024, b'a');
    body.extend_from_slice(b"\r\n--xYzZY--\r\n");

    app.post(format!("/in/{}", source.token))
        .header("content-type", MULTIPART)
        .body(body)
        .await
        .assert_status(413);

    app.assert_database_empty("webhooks").await;

    Ok(())
}

/// A JSON body whose keys, each counted with its parent keys, add up to more than the ten times
/// `LimitBody` that Laravel allows, though the body itself is well under it.
fn json_with_long_keys() -> Vec<u8> {
    let parent = "p".repeat(1024 * 1024);
    let children = (0..300).map(|i| format!(r#""k{i}":{i}"#)).collect::<Vec<_>>().join(",");
    format!(r#"{{"type":"report.ready","{parent}":{{{children}}}}}"#).into_bytes()
}

#[laravel::test]
async fn a_json_body_with_long_keys_is_checked_and_forwarded_byte_for_byte(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("app.test/*", 200);
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("json-secret")?),
    })
    .await?;
    let body = json_with_long_keys();
    let mut mac = Hmac::<Sha256>::new_from_slice(b"json-secret").unwrap();
    mac.update(&body);
    let signature = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .header("x-hub-signature-256", &signature)
        .body(body.clone())
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.body, body);
    assert_eq!(webhook.rejection, None);
    assert_eq!(webhook.content_type.as_deref(), Some("application/json"));

    deliveries::work(10, 1).await?;
    http.assert_sent(|request| {
        request.url() == "https://app.test/webhooks"
            && request.body() == body.as_slice()
            && request.has_header("content-type", "application/json")
    });

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .header("x-hub-signature-256", "sha256=00")
        .body(body)
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn malformed_json_is_refused(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .body(r#"{"type":"invoice.paid","#)
        .await
        .assert_status(400);

    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let bodies: [&[u8]; 4] = [
        b"not json",
        br#"{"name":"\uD800"}"#,
        b"{\"name\":\"\xff\"}",
        deep.as_bytes(),
    ];
    for body in bodies {
        app.post(format!("/in/{}", source.token))
            .header("content-type", "application/vnd.api+json")
            .body(body.to_vec())
            .await
            .assert_status(400);
    }

    app.post("/in/not-a-real-token")
        .header("content-type", "application/json")
        .body("not json")
        .await
        .assert_not_found();

    app.assert_database_empty("webhooks").await;

    Ok(())
}

#[laravel::test]
async fn a_form_with_more_fields_than_laravel_allows_is_stored(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let body = (0..1001)
        .map(|i| format!("field{i}=value{i}"))
        .collect::<Vec<_>>()
        .join("&");

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.clone())
        .await
        .assert_ok();

    let webhook = Webhook::first_where(Webhook::source_id.eq(source.id)).await?.unwrap();
    assert_eq!(webhook.body, body.as_bytes());
    assert_eq!(
        webhook.content_type.as_deref(),
        Some("application/x-www-form-urlencoded")
    );

    Ok(())
}

#[laravel::test]
async fn a_json_body_over_25_mb_is_refused(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;
    let body = format!(r#"{{"data":"{}"}}"#, "a".repeat(26 * 1024 * 1024));

    app.post(format!("/in/{}", source.token))
        .header("content-type", "application/json")
        .body(body)
        .await
        .assert_status(413);

    app.assert_database_empty("webhooks").await;

    Ok(())
}
