use app::actions::hookdeck::{self, Connection};
use app::models::{AuditEntry, Destination, FilterOn, RatePer, SignatureScheme, Source};
use laravel::db;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn connections() -> Value {
    json!([
        {
            "name": "stripe-billing",
            "source": { "id": "src_1", "name": "Stripe", "type": "STRIPE", "config": {} },
            "destination": {
                "name": "billing", "type": "HTTP",
                "config": { "url": "https://billing.test/hooks", "delivery_policy": { "rate": 600, "period": "hour" } }
            },
            "rules": [
                { "type": "filter", "body": { "type": { "$startsWith": "invoice." } } },
                { "type": "deduplicate", "include_fields": ["body.id"], "window": 300000 }
            ]
        },
        {
            "name": "stripe-app",
            "source": { "id": "src_1", "name": "Stripe", "type": "STRIPE", "config": {} },
            "destination": { "name": "app", "type": "HTTP", "config": { "url": "https://app.test/hooks" } },
            "rules": [
                { "type": "filter", "body": { "data": { "object": { "amount": { "$gte": 100 } } } } },
                { "type": "transform", "transformation_id": "trs_1" }
            ]
        },
        {
            "name": "github-cli",
            "source": { "id": "src_2", "name": "GitHub", "type": "WEBHOOK", "config": {} },
            "destination": { "name": "cli", "type": "CLI", "config": { "path": "/" } },
            "rules": []
        },
        {
            "name": "github-ci",
            "source": { "id": "src_2", "name": "GitHub", "type": "WEBHOOK", "config": {} },
            "destination": {
                "name": "ci", "type": "HTTP",
                "config": { "url": "https://ci.test/github", "delivery_policy": { "rate": 5, "period": "second" } }
            },
            "rules": [{ "type": "filter", "headers": { "x-github-event": "push" } }]
        }
    ])
}

fn sources() -> Value {
    json!([
        { "id": "src_1", "name": "Stripe", "type": "STRIPE", "config": { "auth": { "webhook_secret_key": "whsec_test" } } },
        {
            "id": "src_2", "name": "GitHub", "type": "WEBHOOK",
            "config": { "auth_type": "HMAC", "auth": { "algorithm": "sha256", "header_key": "x-hub-signature-256", "webhook_secret_key": "gh_secret" } }
        }
    ])
}

fn fake_hookdeck() -> client::HttpFake {
    client::fake()
        .with(
            "api.hookdeck.com/2026-09-01/connections*",
            client::response().json(json!({ "models": connections(), "pagination": { "next": null } })),
        )
        .with(
            "api.hookdeck.com/2026-09-01/sources/src_1*",
            client::response().json(&sources()[0]),
        )
        .with(
            "api.hookdeck.com/2026-09-01/sources/src_2*",
            client::response().json(&sources()[1]),
        )
}

#[laravel::test]
async fn connections_become_sources_with_their_settings(_app: Application) -> laravel::Result<()> {
    let mut connections: Vec<Connection> = serde_json::from_value(connections())?;
    let secrets: Vec<hookdeck::HookdeckSource> = serde_json::from_value(sources())?;
    for connection in &mut connections {
        connection.source.config = secrets
            .iter()
            .find(|s| s.id == connection.source.id)
            .unwrap()
            .config
            .clone();
    }

    let plans = hookdeck::plan(&connections);
    let stripe = plans.iter().find(|plan| plan.name == "Stripe").unwrap();
    let github = plans.iter().find(|plan| plan.name == "GitHub").unwrap();

    assert_eq!(stripe.signature_scheme, Some(SignatureScheme::Stripe));
    assert_eq!(stripe.signing_secret.as_deref(), Some("whsec_test"));
    assert!(
        stripe
            .notes
            .iter()
            .any(|note| note.contains("dropped duplicates by body.id within 300s")),
        "duplicate checks aren't guessed at, only described"
    );
    assert_eq!(stripe.destinations.len(), 2);
    assert_eq!(
        stripe.destinations[0].filter,
        Some((FilterOn::Body, "type".to_owned(), "invoice.*".to_owned()))
    );
    assert_eq!(stripe.destinations[0].rate_limit, Some((10, RatePer::Minute)));
    assert_eq!(
        stripe.destinations[1].filter, None,
        "a range filter can't be expressed, so it isn't guessed at"
    );
    assert!(
        stripe
            .notes
            .iter()
            .any(|note| note.contains("600 an hour is now 10 a minute"))
    );
    assert!(
        stripe
            .notes
            .iter()
            .any(|note| note.contains("stripe-app's filter couldn't be imported"))
    );
    assert!(stripe.notes.iter().any(|note| note.contains("transformation")));

    assert_eq!(github.signature_scheme, Some(SignatureScheme::Hmac));
    assert_eq!(github.signature_header.as_deref(), Some("x-hub-signature-256"));
    assert_eq!(github.destinations.len(), 1);
    assert_eq!(
        github.destinations[0].filter,
        Some((FilterOn::Header, "x-github-event".to_owned(), "push".to_owned()))
    );
    assert_eq!(github.destinations[0].rate_limit, Some((5, RatePer::Second)));
    assert!(github.notes.iter().any(|note| note.contains("Skipped github-cli")));

    Ok(())
}

#[laravel::test]
async fn the_import_command_creates_sources_once(app: Application) -> laravel::Result<()> {
    let http = fake_hookdeck();

    app.command("import hookdeck --api-key hk_test")
        .await
        .assert_successful()
        .assert_output_contains("/in/")
        .assert_error_output_contains("Imported 2 sources.");

    http.assert_sent(|request| {
        request
            .url()
            .starts_with("https://api.hookdeck.com/2026-09-01/sources/src_1")
            && request.url().contains("include=config.auth")
            && request.header("authorization") == Some("Bearer hk_test")
    });

    let stripe = Source::query()
        .filter(Source::name.eq("Stripe"))
        .first()
        .await?
        .unwrap();
    assert_eq!(stripe.signature_scheme, Some(SignatureScheme::Stripe));
    assert_eq!(stripe.secret().readable().as_deref(), Some("whsec_test"));
    let destinations: Vec<Destination> = stripe.destinations().await?;
    assert_eq!(destinations[0].url, "https://billing.test/hooks");
    assert_eq!(
        stripe.connections().await?[0].filter_values.as_deref(),
        Some("invoice.*")
    );
    assert_eq!(destinations[0].rate_limit, Some(10));
    let logged = AuditEntry::query().first_or_fail().await?;
    assert_eq!(
        logged.sentence(),
        "A command on the server imported 2 sources from Hookdeck."
    );

    app.command("import hookdeck --api-key hk_test")
        .await
        .assert_successful()
        .assert_error_output_contains("Skipped Stripe: a source with that name already exists.");
    assert_eq!(Source::query().count().await?, 2);
    app.assert_database_count("audit_entries", 1).await;

    Ok(())
}

#[laravel::test]
async fn a_dry_run_reads_every_page_and_creates_nothing(app: Application) -> laravel::Result<()> {
    let all = connections();
    let (first, rest) = all.as_array().unwrap().split_at(2);
    let http = client::fake()
        .with(
            "api.hookdeck.com/2026-09-01/connections*",
            client::sequence()
                .push(client::response().json(json!({ "models": first, "pagination": { "next": "web_3" } })))
                .push(client::response().json(json!({ "models": rest, "pagination": { "next": null } }))),
        )
        .with(
            "api.hookdeck.com/2026-09-01/sources/src_1*",
            client::response().json(&sources()[0]),
        )
        .with(
            "api.hookdeck.com/2026-09-01/sources/src_2*",
            client::response().json(&sources()[1]),
        );

    app.command("import hookdeck --api-key hk_test --dry-run")
        .await
        .assert_successful()
        .assert_output_contains("https://ci.test/…")
        .assert_error_output_contains("Nothing was created.");
    assert_eq!(Source::query().count().await?, 0);
    http.assert_sent(|request| request.url().contains("next=web_3"));

    Ok(())
}

#[laravel::test]
async fn a_bad_api_key_is_explained(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("api.hookdeck.com/*", 401);

    app.command("import hookdeck --api-key wrong")
        .await
        .assert_failed()
        .assert_error_output_contains("Hookdeck didn't accept that API key");

    Ok(())
}

fn connection(rules: Value, destination: Value, source_config: Value) -> Connection {
    serde_json::from_value(json!({
        "name": "orders",
        "source": { "id": "src_9", "name": "Shop", "type": "WEBHOOK", "authenticated": true, "config": source_config },
        "destination": { "name": "app", "type": "HTTP", "config": destination },
        "rules": rules
    }))
    .unwrap()
}

#[laravel::test]
async fn anything_that_would_change_behaviour_is_left_out_and_explained(_app: Application) -> laravel::Result<()> {
    let url = json!({ "url": "https://shop.test/hooks" });
    let filter_of = |condition: Value| {
        let rules = json!([{ "type": "filter", "body": condition }]);
        hookdeck::plan(&[connection(rules, url.clone(), json!({}))])[0].destinations[0]
            .filter
            .clone()
    };

    assert_eq!(filter_of(json!({ "kind": { "$eq": "paid" } })).unwrap().2, "paid");
    assert_eq!(
        filter_of(json!({ "kind": { "$endsWith": ".paid" } })).unwrap().2,
        "*.paid"
    );
    for condition in [
        json!({ "tags": ["vip", "rush"] }),
        json!({ "kind": { "$in": ["paid", "refunded"] } }),
        json!({ "kind": { "$neq": "test" } }),
        json!({ "kind": "!test" }),
        json!({ "kind": " paid" }),
        json!({ "kind": "" }),
        json!({ "data.kind": "paid" }),
    ] {
        assert_eq!(filter_of(condition.clone()), None, "{condition}");
    }

    let plan = &hookdeck::plan(&[connection(
        Value::Null,
        json!({
            "url": "https://shop.test/hooks",
            "auth_type": "BEARER_TOKEN",
            "http_method": "PUT",
            "delivery_policy": { "rate": 2, "period": "second", "groups": ["body.shop_id"] }
        }),
        json!({ "auth_type": "HMAC", "auth": { "encoding": "base64url", "webhook_secret_key": "s" } }),
    )])[0];
    assert_eq!(plan.destinations.len(), 1, "rules can be null");
    assert_eq!(plan.signature_scheme, None);
    for expected in ["HMAC signatures", "bearer token credentials", "as PUT", "per group"] {
        assert!(
            plan.notes.iter().any(|note| note.contains(expected)),
            "{expected}: {:?}",
            plan.notes
        );
    }

    let unknown_auth = &hookdeck::plan(&[connection(json!([]), url.clone(), json!({}))])[0];
    assert!(unknown_auth.notes.iter().any(|note| note.contains("can't be imported")));

    Ok(())
}

#[laravel::test]
async fn a_signature_check_without_its_secret_lands_unchecked(_app: Application) -> laravel::Result<()> {
    let url = json!({ "url": "https://shop.test/hooks" });

    let stripe = &hookdeck::plan(&[connection(
        json!([]),
        url.clone(),
        json!({ "auth_type": "STRIPE", "auth": {} }),
    )])[0];
    assert_eq!(stripe.signature_scheme, Some(SignatureScheme::Stripe));
    assert_eq!(stripe.signing_secret, None);
    assert!(
        stripe
            .notes
            .iter()
            .any(|note| note.contains("didn't share the signing secret"))
    );

    let hmac = &hookdeck::plan(&[connection(
        json!([]),
        url,
        json!({ "auth_type": "HMAC", "auth": { "algorithm": "sha256", "header_key": "x-signature" } }),
    )])[0];
    assert_eq!(hmac.signature_scheme, Some(SignatureScheme::Hmac));
    assert_eq!(hmac.signature_header.as_deref(), Some("x-signature"));
    assert_eq!(hmac.signing_secret, None);

    Ok(())
}

#[laravel::test]
async fn typed_filters_and_retries_are_imported_with_a_note(_app: Application) -> laravel::Result<()> {
    let rules = json!([
        { "type": "filter", "body": { "amount": { "$eq": 100 } } },
        { "type": "retry", "strategy": "exponential", "count": 5, "interval": 60000 }
    ]);
    let plan = &hookdeck::plan(&[connection(
        rules,
        json!({ "url": "https://shop.test/hooks" }),
        json!({}),
    )])[0];

    assert_eq!(
        plan.destinations[0].filter,
        Some((FilterOn::Body, "amount".to_owned(), "100".to_owned()))
    );
    for expected in [
        "Unmissed compares text, so the text \"100\" matches too",
        "retried up to 5 times",
    ] {
        assert!(
            plan.notes.iter().any(|note| note.contains(expected)),
            "{expected}: {:?}",
            plan.notes
        );
    }

    Ok(())
}

#[laravel::test]
async fn an_existing_source_with_the_same_name_in_another_case_is_skipped(app: Application) -> laravel::Result<()> {
    let _http = fake_hookdeck();
    Source::factory().create().await?;
    db::query!("UPDATE sources SET name = 'STRIPE'").statement().await?;

    app.command("import hookdeck --api-key hk_test --dry-run")
        .await
        .assert_successful()
        .assert_output_contains("Skipped: a source with that name already exists.");

    app.command("import hookdeck --api-key hk_test")
        .await
        .assert_successful()
        .assert_error_output_contains("Skipped Stripe: a source with that name already exists.");
    assert_eq!(Source::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_dry_run_hides_secrets_in_destination_urls(app: Application) -> laravel::Result<()> {
    let mut all = connections();
    all[3]["destination"]["config"]["url"] = json!("https://user:pass@ci.test/github?token=s3cret");
    let _http = client::fake()
        .with(
            "api.hookdeck.com/2026-09-01/connections*",
            client::response().json(json!({ "models": all, "pagination": { "next": null } })),
        )
        .with(
            "api.hookdeck.com/2026-09-01/sources/src_1*",
            client::response().json(&sources()[0]),
        )
        .with(
            "api.hookdeck.com/2026-09-01/sources/src_2*",
            client::response().json(&sources()[1]),
        );

    let result = app.command("import hookdeck --api-key hk_test --dry-run").await;
    result
        .assert_successful()
        .assert_output_contains("https://ci.test/…")
        .assert_output_missing("s3cret")
        .assert_output_missing("user:pass")
        .assert_output_missing("/github");

    Ok(())
}

#[laravel::test]
async fn named_senders_keep_their_own_signature_check(_app: Application) -> laravel::Result<()> {
    let url = json!({ "url": "https://app.test/hooks" });

    for (kind, scheme) in [
        ("POLAR", SignatureScheme::Polar),
        ("CLERK", SignatureScheme::Clerk),
        ("RESEND", SignatureScheme::Resend),
        ("DODO_PAYMENTS", SignatureScheme::DodoPayments),
        ("LEMON_SQUEEZY", SignatureScheme::LemonSqueezy),
        ("CAL_COM", SignatureScheme::CalCom),
        ("MERCURY", SignatureScheme::Mercury),
        ("SVIX", SignatureScheme::StandardWebhooks),
    ] {
        let plan = &hookdeck::plan(&[connection(
            json!([]),
            url.clone(),
            json!({ "auth_type": kind, "auth": { "webhook_secret_key": "whsec_c2VjcmV0" } }),
        )])[0];

        assert_eq!(plan.signature_scheme, Some(scheme), "{kind}");
        assert_eq!(plan.signing_secret.as_deref(), Some("whsec_c2VjcmV0"), "{kind}");
        assert_eq!(plan.signature_header, None, "{kind}");
    }

    Ok(())
}

#[laravel::test]
async fn a_supabase_header_check_is_imported(_app: Application) -> laravel::Result<()> {
    let plan = &hookdeck::plan(&[connection(
        json!([]),
        json!({ "url": "https://app.test/hooks" }),
        json!({ "auth_type": "SUPABASE", "auth": { "header_key": "x-webhook-secret", "api_key": "a-long-random-value" } }),
    )])[0];

    assert_eq!(plan.signature_scheme, Some(SignatureScheme::Supabase));
    assert_eq!(plan.signature_header.as_deref(), Some("x-webhook-secret"));
    assert_eq!(plan.signing_secret.as_deref(), Some("a-long-random-value"));

    Ok(())
}
