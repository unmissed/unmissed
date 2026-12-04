use app::actions::hookdeck::{self, Connection};
use app::models::{DedupeBy, Destination, FilterOn, RatePer, SignatureScheme, Source};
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
                { "type": "deduplicate", "include_fields": ["body.id"], "window": 300 }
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
            "rules": [{ "type": "filter", "headers": { "x-github-event": ["push", "pull_request"] } }]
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
            "api.hookdeck.com/2026-09-01/sources*",
            client::response().json(json!({ "models": sources(), "pagination": { "next": null } })),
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
    assert_eq!(
        stripe.dedupe,
        Some((DedupeBy::Id, Some(FilterOn::Body), Some("id".to_owned())))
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
            .any(|note| note.contains("stripe-app's filter is too complex"))
    );
    assert!(stripe.notes.iter().any(|note| note.contains("transformation")));

    assert_eq!(github.signature_scheme, Some(SignatureScheme::Hmac));
    assert_eq!(github.signature_header.as_deref(), Some("x-hub-signature-256"));
    assert_eq!(github.destinations.len(), 1);
    assert_eq!(
        github.destinations[0].filter,
        Some((
            FilterOn::Header,
            "x-github-event".to_owned(),
            "push\npull_request".to_owned()
        ))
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
        request.url().starts_with("https://api.hookdeck.com/2026-09-01/sources")
            && request.url().contains("include=config.auth")
            && request.header("authorization") == Some("Bearer hk_test")
    });

    let stripe = Source::query()
        .filter(Source::name.eq("Stripe"))
        .first()
        .await?
        .unwrap();
    assert_eq!(stripe.signature_scheme, Some(SignatureScheme::Stripe));
    assert_eq!(stripe.signing_secret.as_deref().map(String::as_str), Some("whsec_test"));
    let destinations: Vec<Destination> = stripe.destinations().await?;
    assert_eq!(destinations[0].url, "https://billing.test/hooks");
    assert_eq!(destinations[0].filter_values.as_deref(), Some("invoice.*"));
    assert_eq!(destinations[0].rate_limit, Some(10));

    app.command("import hookdeck --api-key hk_test")
        .await
        .assert_successful()
        .assert_error_output_contains("Skipped Stripe: a source with that name already exists.");
    assert_eq!(Source::query().count().await?, 2);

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
            "api.hookdeck.com/2026-09-01/sources*",
            client::response().json(json!({ "models": sources(), "pagination": {} })),
        );

    app.command("import hookdeck --api-key hk_test --dry-run")
        .await
        .assert_successful()
        .assert_output_contains("https://ci.test/github")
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
