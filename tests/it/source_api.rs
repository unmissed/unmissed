use app::actions::{deliveries, webhooks};
use app::models::{
    ApiToken, AuditAction, AuditEntry, AuditVia, Connection, Delivery, Destination, DestinationId, FilterOn, Role,
    Secret, SignatureScheme, Source, User, Webhook,
};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

async fn token_for(user: &User) -> laravel::Result<String> {
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: user.id,
        name: "Claude",
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    Ok(token)
}

async fn admin_token() -> laravel::Result<(User, String)> {
    let admin = User::factory().create().await?;
    let token = token_for(&admin).await?;

    Ok((admin, token))
}

async fn receive(source: &Source) -> laravel::Result<Webhook> {
    webhooks::receive(source, "POST", vec![], b"{}".to_vec()).await
}

#[laravel::test]
async fn an_admin_creates_a_source_with_its_receiving_url(app: Application) -> laravel::Result<()> {
    let (admin, token) = admin_token().await?;

    let created = app
        .post("/api/v1/sources")
        .token(&token)
        .json(json!({
            "name": "Stripe",
            "forward_url": "https://user:pass@app.test/stripe?key=abc",
            "signature_scheme": "stripe",
            "signing_secret": "whsec_abc123",
            "retention_days": 30,
        }))
        .await
        .assert_created()
        .assert_json_path("name", "Stripe")
        .assert_json_path("has_signing_secret", true)
        .assert_json_path("signatures_unchecked", false)
        .assert_json_path("retention_days", 30)
        .assert_json_path("destinations.0.url", "https://app.test/…")
        .assert_json_missing_path("signing_secret")
        .assert_json_missing_path("token")
        .json();

    let source = Source::query().first().await?.unwrap();
    assert_eq!(
        created["receiving_url"].as_str(),
        Some(
            format!(
                "{}/in/{}",
                laravel::config().app.url.trim_end_matches('/'),
                source.token
            )
            .as_str()
        )
    );
    assert!(!created.to_string().contains("whsec_abc123"));
    assert_eq!(source.secret().readable().as_deref(), Some("whsec_abc123"));
    assert_eq!(
        source.destinations().await?[0].url,
        "https://user:pass@app.test/stripe?key=abc"
    );

    let entry = AuditEntry::query().first().await?.unwrap();
    assert_eq!(entry.action, AuditAction::SourceCreated);
    assert_eq!(
        (entry.via, entry.via_name.as_deref()),
        (AuditVia::ApiToken, Some("Claude"))
    );
    assert_eq!(
        entry.sentence(),
        format!("{}, via Claude, created the source Stripe.", admin.email)
    );

    Ok(())
}

#[laravel::test]
async fn a_source_can_start_without_a_destination(app: Application) -> laravel::Result<()> {
    let (_, token) = admin_token().await?;

    app.post("/api/v1/sources")
        .token(&token)
        .json(json!({ "name": "GitHub" }))
        .await
        .assert_created()
        .assert_json_count_at("destinations", 0)
        .assert_json_path("signature_scheme", Value::Null);
    app.assert_database_count("destinations", 0).await;

    Ok(())
}

#[laravel::test]
async fn bad_settings_say_what_to_send(app: Application) -> laravel::Result<()> {
    let (_, token) = admin_token().await?;
    Source::factory().create().await?;
    let taken = Source::query().first().await?.unwrap().name;

    app.post("/api/v1/sources")
        .token(&token)
        .json(json!({ "name": taken }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.name.0", "You already have a source with that name.");
    app.post("/api/v1/sources")
        .token(&token)
        .json(json!({ "name": "Shop", "signature_scheme": "hmac" }))
        .await
        .assert_unprocessable()
        .assert_json_path(
            "errors.signature_header.0",
            "Enter a signature header, like X-Signature.",
        );
    app.post("/api/v1/sources")
        .token(&token)
        .json(json!({ "name": "Shop", "signature_scheme": "nobody" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["signature_scheme"]);
    app.post("/api/v1/destinations")
        .token(&token)
        .json(json!({ "url": "not a url" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["url"]);
    app.assert_database_count("sources", 1).await;
    app.assert_database_count("audit_entries", 0).await;

    Ok(())
}

#[laravel::test]
async fn changing_the_secret_header_never_shows_a_filter_on_it(app: Application) -> laravel::Result<()> {
    let (admin, token) = admin_token().await?;
    let source = create!(Source {
        name: "Supabase",
        token: Source::new_token(),
        signature_scheme: SignatureScheme::Supabase,
        signature_header: "X-Inbound",
        signing_secret: Source::seal("a-long-random-value")?,
        retention_days: 30,
    })
    .await?;
    let destination = source.add_destination("https://app.test/hooks").await?;
    let mut connection = Connection::query()
        .filter(Connection::source_id.eq(source.id))
        .first_or_fail()
        .await?;
    update!(connection {
        filter_on: Some(FilterOn::Header),
        filter_field: Some("X-Inbound".to_owned()),
        filter_values: Some("a-long-random-value".to_owned()),
    })
    .await?;
    let shown = async || {
        app.get(format!("/api/v1/sources/{}", source.id))
            .token(&token)
            .await
            .assert_ok()
            .json()["destinations"][0]["filter_values"]
            .clone()
    };
    assert_eq!(shown().await, "hidden");

    for change in [
        json!({ "signature_header": "X-Other", "signing_secret": "another-long-random-value" }),
        json!({ "signature_scheme": null, "signature_header": null, "signing_secret": null }),
    ] {
        app.patch(format!("/api/v1/sources/{}", source.id))
            .token(&token)
            .json(change.clone())
            .await
            .assert_ok();

        assert_eq!(shown().await, "hidden", "after {change}");
    }

    // An admin sees the values in the app. Keeping one while editing the filter keeps it hidden.
    app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&admin)
        .form([
            ("url", "https://app.test/hooks"),
            ("filter_on", "header"),
            ("filter_field", "X-Renamed"),
            ("filter_values", "a-long-random-value, push"),
        ])
        .await
        .assert_redirect();
    assert_eq!(shown().await, "hidden");

    // Wholly new values are judged on their own.
    app.patch(format!("/api/v1/sources/{}/destinations/{}", source.id, destination.id))
        .token(&token)
        .json(json!({ "filter_values": "deploy" }))
        .await
        .assert_ok();
    assert_eq!(shown().await, "deploy");

    Ok(())
}

#[laravel::test]
async fn a_patch_changes_only_what_it_sends(app: Application) -> laravel::Result<()> {
    let (_, token) = admin_token().await?;
    let source = create!(Source {
        name: "Stripe",
        token: Source::new_token(),
        signature_scheme: SignatureScheme::Stripe,
        signing_secret: Source::seal("whsec_old")?,
        retention_days: 30,
    })
    .await?;

    app.patch(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .json(json!({ "retention_days": 90 }))
        .await
        .assert_ok()
        .assert_json_path("name", "Stripe")
        .assert_json_path("signature_scheme", "stripe")
        .assert_json_path("has_signing_secret", true)
        .assert_json_path("retention_days", 90);
    let saved = Source::find(source.id).await?.unwrap();
    assert_eq!(saved.secret().readable().as_deref(), Some("whsec_old"));

    app.patch(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .json(json!({ "signing_secret": "whsec_new" }))
        .await
        .assert_ok();
    let saved = Source::find(source.id).await?.unwrap();
    assert_eq!(saved.secret().readable().as_deref(), Some("whsec_new"));

    app.patch(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .json(json!({ "signing_secret": null }))
        .await
        .assert_ok()
        .assert_json_path("has_signing_secret", false)
        .assert_json_path("signatures_unchecked", true);
    assert!(matches!(Source::find(source.id).await?.unwrap().secret(), Secret::None));

    app.patch(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .json(json!({ "name": "" }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.name.0", "Enter a name.");

    let changes: Vec<usize> = AuditEntry::query()
        .order_by(AuditEntry::id)
        .get()
        .await?
        .iter()
        .map(|entry| entry.changes.len())
        .collect();
    assert_eq!(changes, [1, 1, 1]);

    Ok(())
}

#[laravel::test]
async fn members_and_viewers_look_but_dont_change(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let viewer = User::factory().viewer().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);

    for (user, sees_url) in [(&member, true), (&viewer, false)] {
        let token = token_for(user).await?;

        app.get("/api/v1/sources")
            .token(&token)
            .await
            .assert_ok()
            .assert_json_count(1)
            .assert_json_path_where("0.receiving_url", |url: Value| url.is_string() == sees_url);
        app.get(format!("/api/v1/sources/{}", source.id))
            .token(&token)
            .await
            .assert_ok()
            .assert_json_path_where("receiving_url", |url: Value| url.is_string() == sees_url);
        app.get(format!("/api/v1/destinations/{}", destination.id))
            .token(&token)
            .await
            .assert_ok()
            .assert_json_path("sources.0.name", source.name.as_str());

        let writes = [
            app.post("/api/v1/sources")
                .token(&token)
                .json(json!({ "name": "GitHub" }))
                .await,
            app.patch(format!("/api/v1/sources/{}", source.id))
                .token(&token)
                .json(json!({ "name": "Renamed" }))
                .await,
            app.delete(format!("/api/v1/sources/{}", source.id)).token(&token).await,
            app.post("/api/v1/destinations")
                .token(&token)
                .json(json!({ "url": "https://other.test" }))
                .await,
            app.patch(format!("/api/v1/destinations/{}", destination.id))
                .token(&token)
                .json(json!({ "rate_limit": 1 }))
                .await,
            app.delete(format!("/api/v1/destinations/{}", destination.id))
                .token(&token)
                .await,
            app.post(format!("/api/v1/sources/{}/destinations", source.id))
                .token(&token)
                .json(json!({ "destination_id": destination.id }))
                .await,
            app.patch(format!("/api/v1/sources/{}/destinations/{}", source.id, destination.id))
                .token(&token)
                .json(json!({ "filter_values": null }))
                .await,
            app.delete(format!("/api/v1/sources/{}/destinations/{}", source.id, destination.id))
                .token(&token)
                .await,
        ];
        for response in writes {
            response
                .assert_forbidden()
                .assert_json_path("message", "Only admins can do that. Ask an admin on your team.");
        }
    }

    app.assert_database_count("sources", 1).await;
    app.assert_database_count("destinations", 1).await;
    app.assert_database_count("connections", 1).await;
    app.assert_database_count("audit_entries", 0).await;

    Ok(())
}

#[laravel::test]
async fn destinations_stand_on_their_own_and_hide_their_secrets(app: Application) -> laravel::Result<()> {
    let (_, token) = admin_token().await?;
    let stripe = Source::factory().create().await?;
    let github = Source::factory().create().await?;

    let id = app
        .post("/api/v1/destinations")
        .token(&token)
        .json(json!({ "url": "https://user:pass@app.test/hooks?token=abc", "rate_limit": 10 }))
        .await
        .assert_created()
        .assert_json_path("url", "https://app.test/…")
        .assert_json_path("rate_limit", 10)
        .assert_json_path("rate_limit_per", "second")
        .assert_json_count_at("sources", 0)
        .json()["id"]
        .as_str()
        .unwrap()
        .parse::<DestinationId>()
        .unwrap();

    app.post(format!("/api/v1/sources/{}/destinations", stripe.id))
        .token(&token)
        .json(json!({ "destination_id": id, "filter_field": "type", "filter_values": "invoice.*" }))
        .await
        .assert_created()
        .assert_json_path("filter_on", "body")
        .assert_json_path("filter_values", "invoice.*");
    app.post(format!("/api/v1/sources/{}/destinations", github.id))
        .token(&token)
        .json(json!({ "destination_id": id }))
        .await
        .assert_created();
    app.post(format!("/api/v1/sources/{}/destinations", github.id))
        .token(&token)
        .json(json!({ "destination_id": id }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.destination_id.0", "This source already sends there.");

    // Without a url, the saved one stays, credentials and all.
    app.patch(format!("/api/v1/destinations/{id}"))
        .token(&token)
        .json(json!({ "rate_limit": null }))
        .await
        .assert_ok()
        .assert_json_path("rate_limit", Value::Null)
        .assert_json_count_at("sources", 2);
    assert_eq!(
        Destination::find(id).await?.unwrap().url,
        "https://user:pass@app.test/hooks?token=abc"
    );

    app.patch(format!("/api/v1/sources/{}/destinations/{id}", stripe.id))
        .token(&token)
        .json(json!({ "filter_values": "invoice.paid, customer.*" }))
        .await
        .assert_ok()
        .assert_json_path("filter_field", "type")
        .assert_json_path("filter_values", "invoice.paid, customer.*");
    app.patch(format!("/api/v1/sources/{}/destinations/{id}", stripe.id))
        .token(&token)
        .json(json!({ "filter_values": null }))
        .await
        .assert_ok()
        .assert_json_path("filter_field", Value::Null);

    app.get(format!("/api/v1/sources/{}", stripe.id))
        .token(&token)
        .await
        .assert_json_path("destinations.0.id", id)
        .assert_json_path("destinations.0.url", "https://app.test/…");
    let listed = app.get("/api/v1/destinations").token(&token).await.assert_ok().json();
    assert!(!listed.to_string().contains("token=abc"));
    assert!(!listed.to_string().contains("pass@"));

    Ok(())
}

#[laravel::test]
async fn a_new_url_sends_held_webhooks_there(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("down.test/*", 500).with("up.test/*", 200);
    let (_, token) = admin_token().await?;
    let source = Source::factory()
        .forwarding_to("https://down.test/hooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    receive(&source).await?;
    deliveries::work(10, 1).await?;

    app.patch(format!("/api/v1/destinations/{}", destination.id))
        .token(&token)
        .json(json!({ "url": "https://up.test/hooks" }))
        .await
        .assert_ok()
        .assert_json_path("url", "https://up.test/…");
    app.travel(1.hours());
    deliveries::work(10, 1).await?;

    let delivery = Delivery::query().first().await?.unwrap();
    assert!(delivery.delivered_at.is_some());

    Ok(())
}

#[laravel::test]
async fn deleting_a_source_says_what_went_with_it(app: Application) -> laravel::Result<()> {
    let (admin, token) = admin_token().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    receive(&source).await?;
    receive(&source).await?;

    app.delete(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "deleted": {
                "source": { "id": source.id, "name": source.name },
                "webhooks": 2,
                "disconnected_destination_ids": [destination.id],
            },
            "message": format!("Deleted {} and its 2 webhooks. Its destination stays.", source.name),
        }));

    app.assert_database_count("webhooks", 0).await;
    app.assert_database_count("deliveries", 0).await;
    app.assert_database_count("connections", 0).await;
    assert!(Destination::find(destination.id).await?.is_some());
    let entry = AuditEntry::query().first().await?.unwrap();
    assert_eq!(
        entry.sentence(),
        format!("{}, via Claude, deleted the source {}.", admin.email, source.name)
    );

    Ok(())
}

#[laravel::test]
async fn a_destination_is_deleted_only_once_no_source_sends_there(app: Application) -> laravel::Result<()> {
    let (_, token) = admin_token().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);
    receive(&source).await?;

    app.delete(format!("/api/v1/destinations/{}", destination.id))
        .token(&token)
        .await
        .assert_status(409)
        .assert_json_path(
            "message",
            "A source still sends here. Disconnect every source first, then delete it.",
        );

    app.delete(format!("/api/v1/sources/{}/destinations/{}", source.id, destination.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("dropped", 1)
        .assert_json_path("stopped", 0);
    app.assert_database_count("connections", 0).await;
    app.delete(format!("/api/v1/sources/{}/destinations/{}", source.id, destination.id))
        .token(&token)
        .await
        .assert_not_found();

    app.delete(format!("/api/v1/destinations/{}", destination.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("deleted.destination.id", destination.id)
        .assert_json_path("deleted.deliveries", 0)
        .assert_json_path("message", format!("Deleted destination {}.", destination.id));
    app.assert_database_count("destinations", 0).await;
    app.assert_database_count("webhooks", 1).await;

    let logged: Vec<AuditAction> = AuditEntry::query()
        .order_by(AuditEntry::id)
        .get()
        .await?
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    assert_eq!(
        logged,
        [AuditAction::DestinationDisconnected, AuditAction::DestinationDeleted]
    );

    Ok(())
}

#[laravel::test]
async fn changes_count_toward_the_api_rate_limit(app: Application) -> laravel::Result<()> {
    let (_, token) = admin_token().await?;
    let source = Source::factory().create().await?;
    app.freeze_time();

    for _ in 0..120 {
        app.patch(format!("/api/v1/sources/{}", source.id))
            .token(&token)
            .json(json!({ "retention_days": 30 }))
            .await
            .assert_ok();
    }
    app.post("/api/v1/destinations")
        .token(&token)
        .json(json!({ "url": "https://app.test" }))
        .await
        .assert_status(429)
        .assert_header_present("retry-after");
    app.assert_database_count("destinations", 0).await;
    assert_eq!(Connection::query().count().await?, 0);

    Ok(())
}

/// A destination that one source sends to filtered on its auth header, and another on its body.
async fn credential_filter() -> laravel::Result<(Source, Destination)> {
    let stripe = Source::factory().create().await?;
    let destination = stripe.add_destination("https://app.test/hooks").await?;
    let mut connection = Connection::query()
        .filter(Connection::source_id.eq(stripe.id))
        .first_or_fail()
        .await?;
    update!(connection {
        filter_on: Some(FilterOn::Header),
        filter_field: Some("Authorization".to_owned()),
        filter_values: Some("Bearer sk_live_123".to_owned()),
    })
    .await?;
    let github = Source::factory().create().await?;
    let mut other = github.connect(&destination).await?;
    update!(other {
        filter_on: Some(FilterOn::Body),
        filter_field: Some("type".to_owned()),
        filter_values: Some("push".to_owned()),
    })
    .await?;

    Ok((stripe, destination))
}

#[laravel::test]
async fn a_filter_on_a_credential_comes_back_hidden_for_every_role(app: Application) -> laravel::Result<()> {
    let (stripe, destination) = credential_filter().await?;

    for role in [Role::Admin, Role::Member, Role::Viewer] {
        let user = create!(User::factory() { role: role }).await?;
        let token = token_for(&user).await?;

        let responses = [
            app.get(format!("/api/v1/sources/{}", stripe.id)).token(&token).await,
            app.get("/api/v1/sources").token(&token).await,
            app.get(format!("/api/v1/destinations/{}", destination.id))
                .token(&token)
                .await,
            app.get("/api/v1/destinations").token(&token).await,
        ];
        for response in &responses {
            response.assert_ok();
            assert!(
                !response.text().contains("sk_live_123"),
                "{role:?}: {}",
                response.text()
            );
        }
        responses[0].assert_json_path("destinations.0.filter_values", "hidden");
        responses[2]
            .assert_json_fragment(
                json!({ "id": stripe.id, "filter_field": "Authorization", "filter_values": "hidden" }),
            )
            .assert_json_fragment(json!({ "filter_field": "type", "filter_values": "push" }));
    }

    Ok(())
}

#[laravel::test]
async fn sending_a_hidden_filter_back_keeps_it(app: Application) -> laravel::Result<()> {
    let (_admin, token) = admin_token().await?;
    let (stripe, destination) = credential_filter().await?;
    let path = format!("/api/v1/sources/{}/destinations/{}", stripe.id, destination.id);
    let saved = async || {
        Connection::query()
            .filter(Connection::source_id.eq(stripe.id))
            .first_or_fail()
            .await
            .map(|connection| connection.filter_values)
    };

    app.patch(&path)
        .token(&token)
        .json(json!({ "filter_on": "header", "filter_field": "Authorization", "filter_values": "hidden" }))
        .await
        .assert_ok()
        .assert_json_path("filter_values", "hidden");
    assert_eq!(saved().await?.as_deref(), Some("Bearer sk_live_123"));

    let response = app
        .patch(&path)
        .token(&token)
        .json(json!({ "filter_values": "Bearer sk_live_456" }))
        .await;
    response.assert_ok().assert_json_path("filter_values", "hidden");
    assert!(!response.text().contains("sk_live_456"));
    assert_eq!(saved().await?.as_deref(), Some("Bearer sk_live_456"));

    let other = Source::factory().create().await?;
    app.post(format!("/api/v1/sources/{}/destinations", other.id))
        .token(&token)
        .json(json!({
            "destination_id": destination.id,
            "filter_on": "header",
            "filter_field": "X-Api-Key",
            "filter_values": "key_123",
        }))
        .await
        .assert_created()
        .assert_json_path("filter_values", "hidden");

    Ok(())
}

#[laravel::test]
async fn a_hidden_filter_cant_move_to_another_field(app: Application) -> laravel::Result<()> {
    let (_admin, token) = admin_token().await?;
    let (stripe, destination) = credential_filter().await?;
    let path = format!("/api/v1/sources/{}/destinations/{}", stripe.id, destination.id);
    let saved = async || {
        Connection::query()
            .filter(Connection::source_id.eq(stripe.id))
            .first_or_fail()
            .await
    };

    for moved in [
        json!({ "filter_on": "body", "filter_field": "type" }),
        json!({ "filter_field": "X-Shop", "filter_values": "hidden" }),
        json!({ "filter_on": null }),
    ] {
        let response = app.patch(&path).token(&token).json(moved.clone()).await;
        response.assert_status(422).assert_json_path(
            "errors.filter_values.0",
            "Enter new values to match. The saved ones are hidden and can't move to another field.",
        );
        assert!(!response.text().contains("sk_live_123"), "{moved}");
    }
    assert_eq!(saved().await?.filter_field.as_deref(), Some("Authorization"));
    assert!(
        AuditEntry::query()
            .get()
            .await?
            .iter()
            .all(|entry| !entry.sentence().contains("sk_live_123"))
    );

    app.patch(&path)
        .token(&token)
        .json(json!({ "filter_field": "authorization" }))
        .await
        .assert_ok()
        .assert_json_path("filter_values", "hidden");
    let renamed = saved().await?;
    assert_eq!(renamed.filter_field.as_deref(), Some("authorization"));
    assert_eq!(renamed.filter_values.as_deref(), Some("Bearer sk_live_123"));

    app.patch(&path)
        .token(&token)
        .json(json!({ "filter_on": "body", "filter_field": "type", "filter_values": "invoice.*" }))
        .await
        .assert_ok()
        .assert_json_path("filter_values", "invoice.*");

    Ok(())
}
