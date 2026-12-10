use app::actions::{deliveries, webhooks};
use app::models::{
    ApiToken, AuditAction, AuditEntry, AuditVia, Delivery, DeliveryStatus, Destination, SignatureScheme, Source, User,
    Webhook, WebhookId,
};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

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

/// A source sending to `app.test`, which fails, and `other.test`, which works.
async fn two_destinations() -> laravel::Result<(Source, Destination, Destination)> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks?key=abc")
        .create()
        .await?;
    let failing = source.destinations().await?.remove(0);
    let working = source.add_destination("https://other.test/hooks").await?;

    Ok((source, failing, working))
}

async fn receive(source: &Source, body: &[u8]) -> laravel::Result<Webhook> {
    webhooks::receive(
        source,
        "POST",
        vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("authorization".to_owned(), "Bearer sk_live_123".to_owned()),
            ("stripe-signature".to_owned(), "t=1,v1=abc".to_owned()),
        ],
        body.to_vec(),
    )
    .await
}

fn fake_apps() -> client::HttpFake {
    client::fake()
        .with(
            "app.test/*",
            client::response().status(500).body("Undefined index: customer"),
        )
        .with("other.test/*", 200)
}

#[laravel::test]
async fn the_api_is_at_v1_and_the_old_paths_are_gone(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let source = Source::factory().create().await?;

    app.get("/api/v1/sources")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count(1);
    app.get("/api/v1/webhooks").await.assert_status(401);
    for path in ["/api/sources".to_owned(), format!("/api/sources/{}/stream", source.id)] {
        app.get(path)
            .token(&token)
            .header("unmissed-ids", "prefixed")
            .await
            .assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn a_missing_path_or_wrong_method_answers_in_json(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;

    for request in [app.get("/api/v1/nope"), app.post("/api/v1/nope")] {
        request
            .token(&token)
            .await
            .assert_not_found()
            .assert_header_contains("content-type", "application/json")
            .assert_json_path("message", "Not Found");
    }
    app.put("/api/v1/me")
        .token(&token)
        .header("accept", "text/html")
        .await
        .assert_status(405)
        .assert_header_contains("allow", "GET")
        .assert_header_contains("content-type", "application/json")
        .assert_json_path("message", "Method Not Allowed");

    Ok(())
}

#[laravel::test]
async fn webhooks_are_listed_across_sources_without_bodies(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let (stripe, failing, _) = two_destinations().await?;
    let github = Source::factory()
        .forwarding_to("https://other.test/github")
        .create()
        .await?;
    let failed = receive(&stripe, br#"{"type":"invoice.paid"}"#).await?;
    receive(&github, br#"{"action":"opened"}"#).await?;
    deliveries::work(10, 1).await?;

    app.get("/api/v1/webhooks")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("webhooks", 2)
        .assert_json_path("webhooks.0.source.name", github.name.as_str())
        .assert_json_path("webhooks.1.status", "retrying")
        .assert_json_path("webhooks.1.last_status_code", 500)
        .assert_json_missing_path("webhooks.0.body")
        .assert_json_missing_path("webhooks.0.headers")
        .assert_json_path("next_before", serde_json::Value::Null);

    // A source by name, a destination by id, and a status narrow it down...
    app.get(format!(
        "/api/v1/webhooks?source={}&destination={}&status=retrying",
        stripe.name.to_lowercase().replace(' ', "%20"),
        failing.id
    ))
    .token(&token)
    .await
    .assert_ok()
    .assert_json_count_at("webhooks", 1)
    .assert_json_path("webhooks.0.id", failed.id);

    app.get("/api/v1/webhooks?limit=1")
        .token(&token)
        .await
        .assert_json_count_at("webhooks", 1)
        .assert_json_path_where("next_before", |before: String| before > failed.id.to_string());

    Ok(())
}

#[laravel::test]
async fn webhooks_are_found_between_exact_times(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let source = Source::factory().create().await?;
    let start = laravel::now().timestamp();
    receive(&source, b"early").await?;
    app.travel(2.hours());
    let late = receive(&source, b"late").await?;
    let middle = start.plus(1.hours());

    app.get(format!("/api/v1/webhooks?since={middle}"))
        .token(&token)
        .await
        .assert_json_count_at("webhooks", 1)
        .assert_json_path("webhooks.0.id", late.id);
    app.get(format!("/api/v1/webhooks?until={middle}"))
        .token(&token)
        .await
        .assert_json_count_at("webhooks", 1);
    app.get("/api/v1/webhooks?since=90m")
        .token(&token)
        .await
        .assert_json_count_at("webhooks", 1);

    Ok(())
}

#[laravel::test]
async fn a_filter_that_doesnt_parse_is_an_error_not_ignored(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;

    app.get("/api/v1/webhooks?status=broken")
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path(
            "errors.status.0",
            "Use failed, retrying, pending, delivered, rejected, duplicate or skipped.",
        );
    app.get("/api/v1/webhooks?since=yesterday")
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path_where("errors.since.0", |message: String| message.contains("1h"));
    app.get("/api/v1/webhooks?source=Nope")
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path("errors.source.0", "There's no source with that name or ID.");
    app.get("/api/v1/webhooks?since=2026-12-05T10:00:00Z&until=2026-12-05T09:00:00Z")
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path("errors.until.0", "Make until later than since.");

    Ok(())
}

#[laravel::test]
async fn a_webhook_shows_a_short_body_and_hides_credentials(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let (source, failing, _) = two_destinations().await?;
    let long = "x".repeat(10_000);
    let webhook = receive(&source, long.as_bytes()).await?;
    deliveries::work(10, 1).await?;

    let response = app.get(format!("/api/v1/webhooks/{}", webhook.id)).token(&token).await;
    response
        .assert_ok()
        .assert_json_path("source.name", source.name.as_str())
        .assert_json_path("body.encoding", "text")
        .assert_json_path("body.size", 10_000)
        .assert_json_path("body.truncated", true)
        .assert_json_path(
            "headers",
            json!([
                ["content-type", "application/json"],
                ["authorization", "hidden"],
                ["stripe-signature", "hidden"],
            ]),
        )
        .assert_json_fragment(json!({
            "id": failing.id,
            "url": "https://app.test/…",
            "matches": true,
        }))
        .assert_json_fragment(json!({
            "status_code": 500,
            "response_body": "Undefined index: customer",
        }))
        .assert_json_missing_path("signing_secret")
        .assert_json_missing_path("source.signing_secret");
    assert_eq!(response.json()["body"]["content"].as_str().map(str::len), Some(4096));

    app.get(format!("/api/v1/webhooks/{}?body=full", webhook.id))
        .token(&token)
        .await
        .assert_json_path("body.truncated", false)
        .assert_json_path("body.content", long.as_str());

    let binary = receive(&source, &[0xff, 0x00, 0xfe]).await?;
    app.get(format!("/api/v1/webhooks/{}", binary.id))
        .token(&token)
        .await
        .assert_json_path("body.encoding", "base64")
        .assert_json_path("body.content", "/wD+");

    app.get("/api/v1/webhooks/999999")
        .token(&token)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn failures_are_grouped_by_destination_and_response(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let (source, failing, _) = two_destinations().await?;
    let mut newest = None;
    for _ in 0..3 {
        newest = Some(receive(&source, b"{}").await?);
    }
    deliveries::work(10, 1).await?;

    app.get("/api/v1/failures?since=1h")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("failures", 1)
        .assert_json(json!({
            "failures": [{
                "destination_id": failing.id,
                "url": "https://app.test/…",
                "status_code": 500,
                "error": null,
                "count": 3,
                "retrying": 3,
                "gave_up": 0,
                "sample_webhook_id": newest.map(|webhook| webhook.id),
                "sample_response": "Undefined index: customer",
            }],
        }));

    app.travel(2.hours());
    app.get("/api/v1/failures?since=1h")
        .token(&token)
        .await
        .assert_json_count_at("failures", 0);

    Ok(())
}

#[laravel::test]
async fn resending_a_webhook_goes_only_where_it_failed(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let (source, failing, working) = two_destinations().await?;
    let webhook = receive(&source, b"{}").await?;
    deliveries::work(10, 1).await?;

    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(&token)
        .await
        .assert_status(202)
        .assert_json(json!({ "destination_ids": [failing.id], "message": "Resend queued." }));
    assert_eq!(
        Delivery::query()
            .filter(Delivery::destination_id.eq(working.id))
            .count()
            .await?,
        1,
        "the app that got it doesn't get it again"
    );

    // Once every destination has it, a resend goes to all of them again.
    for mut delivery in Delivery::query().get().await? {
        update!(delivery {
            status: DeliveryStatus::Delivered
        })
        .await?;
    }
    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(&token)
        .await
        .assert_status(202)
        .assert_json_path("destination_ids", json!([failing.id, working.id]));

    app.post(format!(
        "/api/v1/webhooks/{}/resends?destination={}",
        webhook.id, working.id
    ))
    .token(&token)
    .await
    .assert_status(202)
    .assert_json_path("destination_ids", json!([working.id]));

    Ok(())
}

#[laravel::test]
async fn a_webhook_with_nowhere_to_go_says_so(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let source = Source::factory().create().await?;
    let webhook = receive(&source, b"{}").await?;

    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path_where("message", |message: String| message.starts_with("Nothing to resend"));

    Ok(())
}

#[laravel::test]
async fn a_bulk_resend_through_the_api_needs_a_status(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;

    app.post("/api/v1/resends?since=1h")
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path(
            "errors.status.0",
            "Choose a status, like failed, before resending webhooks.",
        );
    app.post("/api/v1/resends?status=&since=1h")
        .token(&token)
        .await
        .assert_status(422)
        .assert_json_path("errors.status.0", "Use a status, like failed, or leave status out.");
    for (query, field, error) in [
        ("dry_run=maybe", "dry_run", "Use true or false."),
        ("dry_run=", "dry_run", "Use true or false."),
        ("dry_run[]=true", "dry_run", "Send dry_run once."),
        ("dry_run=false&dry_run=true", "dry_run", "Send dry_run once."),
        (
            "destination=",
            "destination",
            "Use a destination's ID, or leave destination out.",
        ),
        (
            "before=",
            "before",
            "Use a capped resend's next_before, or leave before out.",
        ),
        // A blank filter mustn't quietly widen a resend to everything.
        ("source=", "source", "Use a source's name or ID, or leave source out."),
        (
            "since=%20",
            "since",
            "Use a time, or a span like 1h, or leave since out.",
        ),
        ("until=", "until", "Use a time, or a span like 1h, or leave until out."),
        ("q=", "q", "Use some text to search for, or leave q out."),
        ("status=failed", "status", "Send status once."),
    ] {
        app.post(format!("/api/v1/resends?status=failed&{query}"))
            .token(&token)
            .await
            .assert_status(422)
            .assert_json_path(&format!("errors.{field}.0"), error);
    }

    Ok(())
}

#[laravel::test]
async fn a_dry_run_says_where_rejected_webhooks_sent_on_before_go(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = token_for(&admin).await?;
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    let forwarded = receive(&source, b"a").await?;
    app.post(format!("/api/v1/webhooks/{}/resends", forwarded.id))
        .token(&token)
        .await
        .assert_status(202);
    let mut delivery = Delivery::query().first_or_fail().await?;
    update!(delivery {
        status: DeliveryStatus::Delivered
    })
    .await?;
    let dry_run = |expected: &'static str| {
        let request = app
            .post(format!(
                "/api/v1/resends?source={}&status=rejected&dry_run=true",
                source.id
            ))
            .token(&token);
        async move {
            request.await.assert_ok().assert_json_path("message", expected);
        }
    };

    dry_run("1 webhook matches. It was already delivered, so a resend sends it to every destination again.").await;
    receive(&source, b"b").await?;
    dry_run(
        "2 webhooks match. A resend sends each to the destinations that didn't get it, or to every destination again if they all did.",
    )
    .await;

    app.post(format!("/api/v1/resends?source={}&status=rejected", source.id))
        .token(&token)
        .await
        .assert_status(202)
        .assert_json_path("resent", 2);
    assert_eq!(
        Delivery::query()
            .filter(Delivery::webhook_id.eq(forwarded.id))
            .count()
            .await?,
        2
    );

    Ok(())
}

#[laravel::test]
async fn a_capped_dry_run_says_when_some_go_to_every_destination_again(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = token_for(&admin).await?;
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    let source_id = source.id;
    let now = laravel::now().timestamp();
    let ids = (0..1200)
        .map(|_| WebhookId::new().uuid().to_string())
        .collect::<Vec<_>>()
        .join(",");
    laravel::db::query!(
        "INSERT INTO webhooks (id, source_id, method, headers, body, size, rejection, created_at, updated_at)
         SELECT id, {source_id}, 'POST', '[]'::jsonb, ''::bytea, 0, 'bad signature', {now}, {now}
         FROM unnest(string_to_array({ids}, ',')::uuid[]) AS id"
    )
    .insert()
    .await?;
    let forwarded = receive(&source, b"a").await?;
    app.post(format!("/api/v1/webhooks/{}/resends", forwarded.id))
        .token(&token)
        .await
        .assert_status(202);
    let mut delivery = Delivery::query().first_or_fail().await?;
    update!(delivery {
        status: DeliveryStatus::Delivered
    })
    .await?;

    app.post(format!("/api/v1/resends?source={source_id}&status=rejected&dry_run=true"))
        .token(&token)
        .await
        .assert_json_path("capped", true)
        .assert_json_path(
            "message",
            "Matched 1,201 webhooks. A resend sends the newest 1,000, each to the destinations that didn't get it, or to every destination again if they all did.",
        );

    Ok(())
}

#[laravel::test]
async fn a_dry_run_counts_without_sending(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let (source, failing, working) = two_destinations().await?;
    receive(&source, b"a").await?;
    receive(&source, b"b").await?;
    deliveries::work(10, 1).await?;

    app.post("/api/v1/resends?status=retrying&since=1h&dry_run=true")
        .token(&token)
        .await
        .assert_ok()
        .assert_json(json!({
            "dry_run": true,
            "matched": 2,
            "resent": 0,
            "capped": false,
            "limit": 1000,
            "next_before": null,
            "message": "2 webhooks match. A resend sends each to the destinations that didn't get it.",
        }));
    app.assert_database_count("deliveries", 4).await;
    app.assert_database_count("audit_entries", 0).await;

    app.post("/api/v1/resends?status=retrying&since=1h")
        .token(&token)
        .await
        .assert_status(202)
        .assert_json_path("resent", 2)
        .assert_json_path("message", "Matched 2 webhooks, resent 2.");
    // The two still retrying are sent now; the destination that has them gets nothing new.
    app.assert_database_count("deliveries", 4).await;
    assert_eq!(
        Delivery::query()
            .filter(Delivery::destination_id.eq(failing.id))
            .filter(Delivery::next_attempt_at.le(laravel::now().timestamp()))
            .count()
            .await?,
        2
    );
    assert_eq!(
        Delivery::query()
            .filter(Delivery::destination_id.eq(working.id))
            .filter(Delivery::status.eq(DeliveryStatus::Delivered))
            .count()
            .await?,
        2
    );

    let entry = AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(entry.action, AuditAction::WebhooksResent);
    assert_eq!(entry.actor_id, Some(user.id));
    assert_eq!(
        (entry.via, entry.via_name.as_deref()),
        (AuditVia::ApiToken, Some("My laptop"))
    );
    assert_eq!(
        entry.sentence(),
        format!("{}, via My laptop, resent 2 webhooks from every source.", user.email)
    );
    assert_eq!(entry.lines(), ["Matching status retrying, received in the last hour."]);

    Ok(())
}

#[laravel::test]
async fn a_bulk_resend_to_one_destination_goes_only_there(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let (source, failing, working) = two_destinations().await?;
    receive(&source, b"{}").await?;
    deliveries::work(10, 1).await?;
    let url = format!("/api/v1/resends?destination={}&status=delivered&since=1h", working.id);

    app.post(format!("{url}&dry_run=true"))
        .token(&token)
        .await
        .assert_json_path("message", "1 webhook matches. A resend sends it to this destination.");
    app.post(url)
        .token(&token)
        .await
        .assert_status(202)
        .assert_json_path("resent", 1);

    let sent = |destination: &Destination| {
        Delivery::query()
            .filter(Delivery::destination_id.eq(destination.id))
            .count()
    };
    assert_eq!(sent(&working).await?, 2, "the picked destination gets it again");
    assert_eq!(sent(&failing).await?, 1, "the other is left alone");

    // Once the source stops sending there, there's nothing to resend to it.
    let working_id = working.id;
    laravel::db::query!("DELETE FROM connections WHERE destination_id = {working_id}")
        .statement()
        .await?;
    app.post(format!(
        "/api/v1/resends?destination={working_id}&status=pending&since=1h&dry_run=true"
    ))
    .token(&token)
    .await
    .assert_json_path("matched", 0);

    Ok(())
}

#[laravel::test]
async fn a_sources_own_signature_header_is_hidden(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let mut source = Source::factory().create().await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Hmac),
        signature_header: Some("X-Verify".to_owned()),
    })
    .await?;
    let webhook = webhooks::receive(
        &source,
        "POST",
        vec![("x-verify".to_owned(), "abc123".to_owned())],
        b"{}".to_vec(),
    )
    .await?;

    app.get(format!("/api/v1/webhooks/{}", webhook.id))
        .token(&token)
        .await
        .assert_json_path("headers", json!([["x-verify", "hidden"]]));

    Ok(())
}

#[laravel::test]
async fn a_capped_bulk_resend_says_how_many_matched(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let source_id = source.id;
    let now = laravel::now().timestamp();
    let ids = (0..1204)
        .map(|_| WebhookId::new().uuid().to_string())
        .collect::<Vec<_>>()
        .join(",");
    laravel::db::query!(
        "INSERT INTO webhooks (id, source_id, method, headers, body, size, created_at, updated_at)
         SELECT id, {source_id}, 'POST', '[]'::jsonb, ''::bytea, 0, {now}, {now}
         FROM unnest(string_to_array({ids}, ',')::uuid[]) AS id"
    )
    .insert()
    .await?;

    app.post(format!("/api/v1/resends?status=skipped&source={source_id}&dry_run=1"))
        .token(&token)
        .await
        .assert_json_path("matched", 1204)
        .assert_json_path("capped", true)
        .assert_json_path("message", "Matched 1,204 webhooks. A resend sends the newest 1,000.");

    let next_before: WebhookId = laravel::db::query!("SELECT id FROM webhooks ORDER BY id DESC OFFSET 999 LIMIT 1")
        .scalar()
        .await?
        .expect("webhooks");
    app.post(format!("/api/v1/resends?status=skipped&source={source_id}"))
        .token(&token)
        .await
        .assert_status(202)
        .assert_json_path("resent", 1000)
        .assert_json_path("next_before", next_before)
        .assert_json_path(
            "message",
            format!(
                "Matched 1,204 webhooks, resent 1,000, the newest first. To resend the rest, send this again with before={next_before}."
            ),
        );
    app.assert_database_count("deliveries", 1000).await;

    app.post(format!(
        "/api/v1/resends?status=skipped&source={source_id}&before={next_before}"
    ))
    .token(&token)
    .await
    .assert_status(202)
    .assert_json_path("next_before", json!(null))
    .assert_json_path("message", "Matched 204 webhooks, resent 204.");
    app.assert_database_count("deliveries", 1204).await;

    Ok(())
}

#[laravel::test]
async fn viewers_tokens_look_but_dont_resend(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;
    // Made before they were a viewer, in case one slips past the role change.
    let token = token_for(&viewer).await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let webhook = receive(&source, b"{}").await?;

    app.get("/api/v1/webhooks").token(&token).await.assert_ok();
    app.post(format!("/api/v1/webhooks/{}/resends", webhook.id))
        .token(&token)
        .await
        .assert_forbidden()
        .assert_json_path("message", "Viewers can only look. Ask an admin to make you a member.");
    app.post("/api/v1/resends?status=pending")
        .token(&token)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn the_api_is_rate_limited_per_person(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let other = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    let other_token = token_for(&other).await?;
    // The limit refills as time passes, so a slow run would never reach it.
    app.freeze_time();

    for _ in 0..10 {
        app.post("/api/v1/resends?status=failed&dry_run=true")
            .token(&token)
            .await
            .assert_ok();
    }
    app.post("/api/v1/resends?status=failed&dry_run=true")
        .token(&token)
        .await
        .assert_status(429)
        .assert_header_present("retry-after")
        .assert_json_path_where("message", |message: String| {
            message.starts_with("Too many requests. Wait ") && message.ends_with(" and try again.")
        });

    for _ in 0..109 {
        app.get("/api/v1/sources").token(&token).await.assert_ok();
    }
    app.get("/api/v1/sources").token(&token).await.assert_status(429);
    app.get("/api/v1/sources").token(&other_token).await.assert_ok();

    Ok(())
}

fn custom_limits() -> Application {
    app::testing::configure()
        .with_env("API_REQUESTS_PER_MINUTE", "5")
        .with_env("BULK_RESENDS_PER_MINUTE", "2")
        .create()
}

#[laravel::test(app = custom_limits)]
async fn the_server_can_change_the_api_limits(app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let token = token_for(&user).await?;
    app.freeze_time();

    for _ in 0..2 {
        app.post("/api/v1/resends?status=failed&dry_run=true")
            .token(&token)
            .await
            .assert_ok();
    }
    app.post("/api/v1/resends?status=failed&dry_run=true")
        .token(&token)
        .await
        .assert_status(429);

    app.get("/api/v1/sources").token(&token).await.assert_ok();
    app.get("/api/v1/sources").token(&token).await.assert_ok();
    app.get("/api/v1/sources").token(&token).await.assert_status(429);

    Ok(())
}

#[laravel::test]
async fn a_limit_that_isnt_a_whole_number_above_zero_stops_startup() {
    for variable in ["API_REQUESTS_PER_MINUTE", "BULK_RESENDS_PER_MINUTE"] {
        for value in ["0", "-5", "ten", "1.5"] {
            let error = app::testing::configure()
                .with_env(variable, value)
                .try_create()
                .err()
                .unwrap_or_else(|| panic!("{variable}={value} starts"));

            assert!(
                error.to_string().contains(&format!(
                    "`{variable}` is set to `{value}`, which is invalid: set it to a whole number of 1 or more, or leave it out for the default"
                )),
                "{error}"
            );
        }
    }
}

#[laravel::test]
async fn whoami_names_the_api_token(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let token = token_for(&member).await?;

    app.get("/api/v1/me")
        .token(token)
        .await
        .assert_ok()
        .assert_json_path("email", member.email.as_str())
        .assert_json_path("role", "member")
        .assert_json_path("access", "full")
        .assert_json_path("via.kind", "api_token")
        .assert_json_path("via.name", "My laptop");

    Ok(())
}

#[laravel::test]
async fn an_id_of_the_wrong_kind_says_which_kind_to_pass(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token_for(&user).await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = source.destinations().await?.remove(0);

    app.get(format!("/api/v1/sources/{}", destination.id))
        .token(&token)
        .await
        .assert_not_found()
        .assert_json_path("message", "That's a destination ID. Pass a source ID, like src_…");
    app.get("/api/v1/webhooks/123")
        .token(&token)
        .await
        .assert_not_found()
        .assert_json_path("message", "That isn't a webhook ID. Pass one like wh_…");
    app.delete(format!("/api/v1/sources/{}/destinations/{}", source.id, source.id))
        .token(&token)
        .await
        .assert_not_found()
        .assert_json_path("message", "That's a source ID. Pass a destination ID, like dst_…");
    app.get(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("id", source.id.to_string());

    Ok(())
}

#[laravel::test]
async fn a_cli_from_before_prefixed_ids_is_told_to_update(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token_for(&user).await?;
    let update = "Update the Unmissed CLI to use this server: run brew upgrade unmissed, or get the latest release at https://github.com/unmissed/cli/releases.";

    for path in ["/api/v1/sources", "/api/v1/me"] {
        app.get(path)
            .token(&token)
            .header("user-agent", "unmissed-cli/0.2.0")
            .await
            .assert_status(426)
            .assert_json_path("message", update);
    }
    app.get("/api/v1/sources")
        .header("user-agent", "unmissed-cli/0.1.0")
        .await
        .assert_status(426);

    app.get("/api/v1/sources")
        .token(&token)
        .header("user-agent", "unmissed-cli/0.2.0")
        .header("unmissed-ids", "prefixed")
        .await
        .assert_ok();
    app.get("/api/v1/sources").token(&token).await.assert_ok();

    Ok(())
}
