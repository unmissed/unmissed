use app::actions::webhooks;
use app::models::{ApiToken, Delivery, DeliveryStatus, Role, SignatureScheme, Source, User, Webhook};
use laravel::model::{create, update};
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
async fn webhooks_are_searched_by_body_headers_or_id(app: Application) -> laravel::Result<()> {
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
    search(&tagged.id.to_string())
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
async fn a_resent_rejected_webhook_stays_rejected_and_shows_its_delivery(app: Application) -> laravel::Result<()> {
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

    for status in ["rejected", "pending"] {
        app.get(format!("/sources/{}?status={status}", source.id))
            .acting_as(&user)
            .await
            .assert_inertia()
            .has_count("events", 1);
    }
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: user.id,
        name: "My laptop",
        token_hash: ApiToken::hash(&token),
    })
    .await?;
    app.get("/api/v1/webhooks?status=rejected")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("webhooks", 1)
        .assert_json_path("webhooks.0.id", forged.id);

    Ok(())
}

#[laravel::test]
async fn header_values_the_api_hides_dont_match_for_anyone(app: Application) -> laravel::Result<()> {
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Hmac),
        signature_header: Some("X-Verify".to_owned()),
    })
    .await?;
    let webhook = receive(
        &source,
        vec![
            ("authorization", "Bearer sk_live_123"),
            ("x-hub-sig", "sha1=f00d"),
            ("x-verify", "v1=deadbeef"),
            ("x-shop", "acme.myshopify.com"),
        ],
        "{}",
    )
    .await?;

    for role in [Role::Admin, Role::Member, Role::Viewer] {
        let user = create!(User::factory() { role: role }).await?;
        let token = ApiToken::new_token();
        create!(ApiToken {
            user_id: user.id,
            name: "My laptop",
            token_hash: ApiToken::hash(&token),
        })
        .await?;

        for (q, found) in [
            ("sk_live_123", 0),
            ("Bearer", 0),
            ("f00d", 0),
            ("deadbeef", 0),
            ("authorization", 1),
            ("x-verify", 1),
            ("acme", 1),
        ] {
            app.get(format!("/sources/{}?q={}", source.id, urlencoding(q)))
                .acting_as(&user)
                .await
                .assert_inertia()
                .has_count("events", found);
            let listed = app
                .get(format!("/api/v1/webhooks?q={}", urlencoding(q)))
                .token(&token)
                .await
                .assert_ok()
                .json();
            let ids: Vec<&str> = listed["webhooks"]
                .as_array()
                .expect("webhooks")
                .iter()
                .filter_map(|webhook| webhook["id"].as_str())
                .collect();
            let expected = if found == 1 {
                vec![webhook.id.to_string()]
            } else {
                vec![]
            };
            assert_eq!(ids, expected, "{role:?} searching the API for {q}");
        }
    }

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
