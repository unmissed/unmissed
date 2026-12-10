use app::actions::webhooks;
use app::models::{AuditEntry, Delivery, DeliveryStatus, SignatureScheme, Source, User, Webhook, WebhookId};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::json;

async fn receive(source: &Source, body: &str) -> laravel::Result<Webhook> {
    webhooks::receive(source, "POST", vec![], body.as_bytes().to_vec()).await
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
async fn every_matching_webhook_is_resent(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let delivered = receive(&source, "a").await?;
    let failed = receive(&source, "b").await?;
    let also_failed = receive(&source, "c").await?;
    fail(&failed).await?;
    fail(&also_failed).await?;

    app.get(format!("/sources/{}?status=failed", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .missing("matching")
        .load_deferred_props()
        .await
        .equals("matching", 2);

    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/sources/{}?status=failed", source.id));

    app.assert_database_count("deliveries", 5).await;
    app.assert_database_has(
        "deliveries",
        json!({ "webhook_id": failed.id.uuid(), "status": "pending" }),
    )
    .await;
    app.assert_database_has(
        "deliveries",
        json!({ "webhook_id": also_failed.id.uuid(), "status": "pending" }),
    )
    .await;
    assert_eq!(
        Delivery::query()
            .filter(Delivery::webhook_id.eq(delivered.id))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn a_bulk_resend_needs_a_filter(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    receive(&source, "a").await?;

    app.post(format!("/sources/{}/replays", source.id))
        .acting_as(&user)
        .await
        .assert_status(422);

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("matching", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn rejected_webhooks_are_resent_only_where_their_filter_matches(app: Application) -> laravel::Result<()> {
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
    let mut connection = source.connections().await?.remove(0);
    update!(connection {
        filter_field: Some("type".to_owned()),
        filter_values: Some("invoice.*".to_owned()),
    })
    .await?;
    let invoice = receive(&source, r#"{"type":"invoice.paid"}"#).await?;
    receive(&source, r#"{"type":"customer.created"}"#).await?;

    app.post(format!("/sources/{}/replays?status=rejected", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 1).await;
    app.assert_database_has("deliveries", json!({ "webhook_id": invoice.id.uuid() }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_broad_resend_leaves_out_rejected_and_duplicate_webhooks(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        dedupe_by: Some(app::models::DedupeBy::Content)
    })
    .await?;
    let original = receive(&source, "same").await?;
    let copy = receive(&source, "same").await?;
    assert!(copy.duplicate_of.is_some());
    fail(&original).await?;

    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    receive(&source, "forged").await?;

    app.get(format!("/sources/{}?since=24h", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("events", 3)
        .load_deferred_props()
        .await
        .equals("matching", 1);

    app.post(format!("/sources/{}/replays?since=24h", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 2).await;
    assert_eq!(
        Delivery::query()
            .filter(Delivery::webhook_id.eq(copy.id))
            .count()
            .await?,
        0
    );

    Ok(())
}

#[laravel::test]
async fn a_bulk_resend_leaves_out_rejected_and_duplicate_webhooks_sent_on_by_hand(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        dedupe_by: Some(app::models::DedupeBy::Content)
    })
    .await?;
    let original = receive(&source, "same").await?;
    let copy = receive(&source, "same").await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    let forged = receive(&source, "forged").await?;
    for webhook in [&copy, &forged] {
        app.post(format!("/webhooks/{}/resends", webhook.id))
            .acting_as(&user)
            .await
            .assert_redirect();
    }
    for webhook in [&original, &copy, &forged] {
        fail(webhook).await?;
    }

    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    let pending = || async {
        Delivery::query()
            .filter(Delivery::status.eq(DeliveryStatus::Pending))
            .pluck(Delivery::webhook_id)
            .await
    };
    assert_eq!(pending().await?, [original.id]);

    // Picking the status is how to send them again, sent on before or not.
    for (status, webhook) in [("rejected", &forged), ("duplicate", &copy)] {
        app.post(format!("/sources/{}/replays?status={status}", source.id))
            .acting_as(&user)
            .await
            .assert_redirect();
        assert!(pending().await?.contains(&webhook.id), "{status}");
    }
    assert_eq!(pending().await?.len(), 3);

    Ok(())
}

#[laravel::test]
async fn duplicates_are_resent_when_picked_on_purpose(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        dedupe_by: Some(app::models::DedupeBy::Content)
    })
    .await?;
    receive(&source, "same").await?;
    let copy = receive(&source, "same").await?;

    app.post(format!("/sources/{}/replays?status=duplicate", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 2).await;
    app.assert_database_has("deliveries", json!({ "webhook_id": copy.id.uuid() }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_bulk_resend_queues_the_oldest_webhook_first(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let first = receive(&source, "a").await?;
    let second = receive(&source, "b").await?;
    let third = receive(&source, "c").await?;
    for webhook in [&first, &second, &third] {
        fail(webhook).await?;
    }

    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    // The order the delivery worker claims them in.
    let queued: Vec<WebhookId> = Delivery::query()
        .filter(Delivery::status.eq(DeliveryStatus::Pending))
        .order_by(Delivery::next_attempt_at)
        .order_by(Delivery::id)
        .pluck(Delivery::webhook_id)
        .await?;
    assert_eq!(queued, [first.id, second.id, third.id]);

    Ok(())
}

#[laravel::test]
async fn a_capped_bulk_resend_queues_the_oldest_of_the_newest_first(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let source_id = source.id;
    let now = laravel::now().timestamp();
    let ids = (0..1001)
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
    let oldest: Vec<WebhookId> = Webhook::query()
        .order_by(Webhook::id)
        .limit(2)
        .pluck(Webhook::id)
        .await?;

    app.post(format!("/sources/{}/replays?status=skipped", source.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 1000).await;
    app.assert_database_missing("deliveries", json!({ "webhook_id": oldest[0].uuid() }))
        .await;
    let next = Delivery::query()
        .order_by(Delivery::next_attempt_at)
        .order_by(Delivery::id)
        .first_or_fail()
        .await?;
    assert_eq!(next.webhook_id, oldest[1]);

    Ok(())
}

#[laravel::test]
async fn webhooks_from_before_the_first_destination_can_be_sent_once_there_is_one(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let viewer = User::factory().viewer().create().await?;
    let source = Source::factory().create().await?;
    receive(&source, "a").await?;
    receive(&source, "b").await?;
    let tab = format!("/sources/{}/destinations", source.id);
    let send = format!("/sources/{}/backlog", source.id);

    // With nowhere to send them, there's nothing to offer yet.
    app.get(&tab)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("backlog", 0);
    app.post(&send).acting_as(&viewer).await.assert_forbidden();

    app.post(&tab)
        .acting_as(&admin)
        .form([("url", "https://app.test/webhooks"), ("signing", "false")])
        .await
        .assert_redirect();
    receive(&source, "c").await?;

    app.get(&tab)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("backlog", 2);
    app.get(format!("/sources/{}", source.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("backlog", 2);
    app.get(&tab)
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .equals("backlog", 0);
    app.post(&send).acting_as(&viewer).await.assert_forbidden();

    app.post(&send)
        .acting_as(&admin)
        .header("referer", &tab)
        .await
        .assert_redirect_to(&tab);

    app.assert_database_count("deliveries", 3).await;
    let audited = AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first_or_fail()
        .await?;
    assert!(audited.lines()[0].starts_with("Matching status not sent, received before "));
    app.get(&tab)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("backlog", 0);

    Ok(())
}

#[laravel::test]
async fn early_webhooks_are_not_offered_while_every_destination_filters(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = Source::factory().create().await?;
    receive(&source, r#"{"type":"customer.created"}"#).await?;
    let tab = format!("/sources/{}/destinations", source.id);

    app.post(&tab)
        .acting_as(&admin)
        .form([
            ("url", "https://app.test/webhooks"),
            ("filter_field", "type"),
            ("filter_values", "invoice.*"),
        ])
        .await
        .assert_redirect();

    app.get(&tab)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("backlog", 0);

    Ok(())
}
