use app::actions::webhooks;
use app::models::{Delivery, DeliveryStatus, SignatureScheme, Source, User, Webhook};
use laravel::model::update;
use laravel::testing::prelude::*;

async fn receive(source: &Source, headers: Vec<(&str, &str)>, body: &str) -> laravel::Result<Webhook> {
    let headers = headers
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();

    webhooks::receive(source, "POST", headers, body.as_bytes().to_vec()).await
}

async fn fail(webhook: &Webhook) -> laravel::Result<()> {
    let mut delivery = Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .first_or_fail()
        .await?;
    update!(delivery {
        status: DeliveryStatus::Failed
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn webhooks_are_filtered_by_outcome(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let sent = receive(&source, vec![], r#"{"n":1}"#).await?;
    let failed = receive(&source, vec![], r#"{"n":2}"#).await?;
    fail(&failed).await?;

    app.get(format!("/sources/{}?status=failed", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", failed.id).etc())
        .equals("filtered", true)
        .equals("filters.status", "failed");

    app.get(format!("/sources/{}?status=pending", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", sent.id).etc());

    app.get(format!("/sources/{}?status=bogus", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 2)
        .equals("filtered", false);

    Ok(())
}

#[laravel::test]
async fn webhooks_are_searched_by_body_headers_or_number(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let invoice = receive(&source, vec![], r#"{"type":"Invoice.Paid","email":"a_b@example.com"}"#).await?;
    let tagged = receive(&source, vec![("x-shop", "acme.myshopify.com")], "{}").await?;
    let unicode = receive(&source, vec![], r#"{"name":"Zoë"}"#).await?;
    receive(&source, vec![], r#"{"email":"axb@example.com"}"#).await?;

    let search = |q: &str| {
        app.get(format!("/sources/{}?q={}", source.id, urlencoding(q)))
            .acting_as(&user)
    };

    search("invoice.paid")
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", invoice.id).etc());
    search("a_b@")
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", invoice.id).etc());
    search("ACME")
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", tagged.id).etc());
    search("Zoë")
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", unicode.id).etc());
    search(&format!("#{}", tagged.id))
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", tagged.id).etc());
    search("nothing-like-this")
        .await
        .assert_inertia()
        .has_count("events", 0);

    Ok(())
}

#[laravel::test]
async fn webhooks_are_filtered_by_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    receive(&source, vec![], "old").await?;

    app.travel(2.hours());
    let recent = receive(&source, vec![], "new").await?;

    app.get(format!("/sources/{}?since=1h", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", recent.id).etc());

    app.get(format!("/sources/{}?since=24h&q=old", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 1);

    Ok(())
}

#[laravel::test]
async fn older_pages_keep_the_filters(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let mut ids = Vec::new();
    for _ in 0..51 {
        ids.push(receive(&source, vec![], "keep").await?.id);
        receive(&source, vec![], "skip").await?;
    }

    app.get(format!("/sources/{}?q=keep", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 50)
        .equals("older", ids[1]);

    app.get(format!("/sources/{}?q=keep&before={}", source.id, ids[1]))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 1)
        .first("events", |event| event.equals("id", ids[0]).etc())
        .equals("older", serde_json::Value::Null)
        .equals("paged", true);

    Ok(())
}

#[laravel::test]
async fn a_resent_rejected_webhook_is_filed_under_its_delivery(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    let forged = receive(&source, vec![], "{}").await?;

    app.get(format!("/sources/{}?status=rejected", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 1);

    app.post(format!("/webhooks/{}/resends", forged.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.get(format!("/sources/{}?status=rejected", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 0);
    app.get(format!("/sources/{}?status=pending", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 1);

    Ok(())
}

fn urlencoding(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
