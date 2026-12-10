use app::actions::actor::{Actor, Via};
use app::actions::search::{EventStatus, Filters, Moment};
use app::actions::{deliveries, failures, resends, search, webhooks};
use app::models::{
    ApiToken, ApiTokenId, AuditAction, AuditEntry, AuditVia, Delivery, DeliveryStatus, DestinationId, Role,
    SignatureScheme, Source, User, Webhook,
};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

async fn actors() -> laravel::Result<Vec<Actor>> {
    Ok(vec![
        Actor::session(User::factory().create().await?),
        Actor::session(User::factory().member().create().await?),
        Actor::session(User::factory().viewer().create().await?),
    ])
}

fn status(error: &laravel::Error) -> u16 {
    error.status().as_u16()
}

fn failed() -> Filters {
    Filters {
        status: Some(EventStatus::Retrying),
        ..Filters::default()
    }
}

/// A webhook to `app.test`, which answers 500, and `other.test`, which takes it.
async fn half_failed() -> laravel::Result<(Source, Webhook)> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    source.add_destination("https://other.test/hooks").await?;
    let webhook = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    deliveries::work(10, 1).await?;

    Ok((source, webhook))
}

fn fake_apps() -> client::HttpFake {
    client::fake()
        .with("app.test/*", client::response().status(500).body("boom"))
        .with("other.test/*", 200)
}

#[laravel::test]
async fn every_role_can_look(_app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let (_, webhook) = half_failed().await?;

    for actor in actors().await? {
        let page = search::list(&actor, &Filters::default(), None, 10).await?;
        assert_eq!(page.webhooks.len(), 1, "{:?} lists webhooks", actor.role());

        let details = webhooks::show(&actor, webhook.clone()).await?;
        assert_eq!(details.deliveries.len(), 2);
        assert_eq!(
            details
                .deliveries
                .iter()
                .map(|delivery| delivery.attempts.len())
                .sum::<usize>(),
            2
        );

        let groups = failures::summary(&actor, &Filters::default()).await?;
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].sample_response.as_deref(), Some("boom"));
    }

    Ok(())
}

#[laravel::test]
async fn admins_and_members_resend_and_viewers_dont(_app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let (_, webhook) = half_failed().await?;

    for actor in actors().await? {
        let one = resends::one(&actor, &webhook, None).await;
        let bulk = resends::bulk(&actor, &failed(), None, false).await;

        match actor.role() {
            Role::Viewer => {
                assert_eq!(status(&one.unwrap_err()), 403);
                assert_eq!(status(&bulk.unwrap_err()), 403);
            }
            role => {
                assert!(one?.is_some(), "{role:?} resends one");
                assert_eq!(bulk?.resent, 1, "{role:?} resends in bulk");
            }
        }
    }

    Ok(())
}

#[laravel::test]
async fn only_admins_forward_rejected_webhooks(_app: Application) -> laravel::Result<()> {
    let mut source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("secret")?),
    })
    .await?;
    let forged = webhooks::receive(&source, "POST", vec![], b"{}".to_vec()).await?;
    let rejected = Filters {
        status: Some(EventStatus::Rejected),
        ..Filters::default()
    };

    for actor in actors().await? {
        let bulk = resends::bulk(&actor, &rejected, None, true).await;
        let one = resends::one(&actor, &forged, None).await;

        if actor.role() == Role::Admin {
            assert!(one?.is_some());
            assert_eq!(bulk?.matched, 1);
        } else {
            assert_eq!(status(&one.unwrap_err()), 403);
            assert_eq!(status(&bulk.unwrap_err()), 403);
        }
    }

    // A member's broad resend leaves out a rejected webhook an admin already forwarded.
    let member = Actor::session(User::factory().member().create().await?);
    let since = Filters {
        since: Some(Moment::parse("1h").expect("a span")),
        ..Filters::default()
    };
    assert_eq!(resends::bulk(&member, &since, None, true).await?.matched, 0);

    Ok(())
}

#[laravel::test]
async fn a_failed_webhook_is_resent_only_where_it_failed(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let (source, webhook) = half_failed().await?;
    let app_test = source.destinations().await?.remove(0);
    let mut retrying = Delivery::first_where(Delivery::destination_id.eq(app_test.id))
        .await?
        .expect("a delivery to app.test");
    update!(retrying {
        status: DeliveryStatus::Failed
    })
    .await?;

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    app.assert_database_count("deliveries", 3).await;
    app.assert_database_has(
        "deliveries",
        json!({ "webhook_id": webhook.id.uuid(), "destination_id": app_test.id.uuid(), "status": "pending" }),
    )
    .await;

    Ok(())
}

/// The webhook's delivery to app.test, which failed, as a delivery the worker gave up on.
async fn given_up(source: &Source) -> laravel::Result<(DestinationId, Delivery)> {
    let app_test = source.destinations().await?.remove(0);
    let mut delivery = Delivery::first_where(Delivery::destination_id.eq(app_test.id))
        .await?
        .expect("a delivery to app.test");
    update!(delivery {
        status: DeliveryStatus::Failed
    })
    .await?;

    Ok((app_test.id, delivery))
}

async fn unfinished(webhook: &Webhook, destination_id: DestinationId) -> laravel::Result<Vec<Delivery>> {
    Delivery::query()
        .filter(Delivery::webhook_id.eq(webhook.id))
        .filter(Delivery::destination_id.eq(destination_id))
        .filter(Delivery::status.is_in([DeliveryStatus::Pending, DeliveryStatus::Retrying]))
        .get()
        .await
}

#[laravel::test]
async fn resends_at_once_queue_one_send(_app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let (source, webhook) = half_failed().await?;
    let (app_test, _) = given_up(&source).await?;
    let person = Actor::session(User::factory().member().create().await?);
    let agent = Actor::new(
        User::factory().create().await?,
        Via::ApiToken {
            id: ApiTokenId::new(),
            name: "Claude".to_owned(),
        },
    );
    let recent = Filters {
        since: Some(Moment::parse("1h").expect("a span")),
        ..Filters::default()
    };

    // A test's queries share one connection, so these interleave rather than truly race. The test
    // below shows the database itself refuses a second unfinished send.
    let (by_person, double_click, to_app_test, in_bulk) = tokio::join!(
        resends::one(&person, &webhook, None),
        resends::one(&person, &webhook, None),
        resends::one(&agent, &webhook, Some(app_test)),
        resends::bulk(&person, &recent, None, false),
    );

    // Each says it's queued, and app.test gets it once.
    assert_eq!(by_person?, Some(vec![app_test]));
    assert_eq!(double_click?, Some(vec![app_test]));
    assert_eq!(to_app_test?, Some(vec![app_test]));
    assert_eq!(in_bulk?.resent, 1);
    assert_eq!(unfinished(&webhook, app_test).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_database_keeps_one_unfinished_send_per_destination(_app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let (source, webhook) = half_failed().await?;
    let app_test = source.destinations().await?.remove(0).id;

    let second = create!(Delivery {
        webhook_id: webhook.id,
        destination_id: app_test,
        status: DeliveryStatus::Pending,
        next_attempt_at: laravel::now(),
    })
    .await;

    assert!(laravel::db::is_unique_violation(&second.unwrap_err()));
    assert_eq!(unfinished(&webhook, app_test).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_stopped_send_leaves_the_one_queued_after_it(_app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let (source, webhook) = half_failed().await?;
    // Stopped, say by a disconnect, then queued again by a resend.
    let (app_test, out) = given_up(&source).await?;
    let person = Actor::session(User::factory().member().create().await?);
    resends::one(&person, &webhook, Some(app_test)).await?;

    deliveries::deliver(out.clone()).await?;

    assert_eq!(Delivery::find_or_fail(out.id).await?.status, DeliveryStatus::Failed);
    let queued = unfinished(&webhook, app_test).await?;
    assert_eq!(queued.len(), 1);
    assert_ne!(queued[0].id, out.id);

    Ok(())
}

#[laravel::test]
async fn a_send_stopped_before_it_goes_isnt_sent(_app: Application) -> laravel::Result<()> {
    let http = fake_apps();
    let (source, _) = half_failed().await?;
    let (_, out) = given_up(&source).await?;

    deliveries::deliver(out.clone()).await?;

    let stopped = Delivery::find_or_fail(out.id).await?;
    assert_eq!(stopped.status, DeliveryStatus::Failed);
    assert_eq!(stopped.attempts_count, 1);
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn a_destination_since_disconnected_doesnt_stop_a_resend(app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let (source, webhook) = half_failed().await?;
    let app_test = source.destinations().await?.remove(0);
    let app_test_id = app_test.id;
    laravel::db::query!("DELETE FROM connections WHERE destination_id = {app_test_id}")
        .statement()
        .await?;

    // other.test has it and app.test is gone, so it goes to other.test again.
    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.assert_database_count("deliveries", 3).await;
    app.assert_database_missing(
        "deliveries",
        json!({ "destination_id": app_test.id.uuid(), "status": "pending" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn an_agent_names_a_status_before_resending_in_bulk(_app: Application) -> laravel::Result<()> {
    let user = User::factory().member().create().await?;
    let agent = Actor::new(
        user.clone(),
        Via::ApiToken {
            id: ApiTokenId::new(),
            name: "CI".to_owned(),
        },
    );
    let since = Filters {
        since: Some(Moment::parse("1h").expect("a span")),
        ..Filters::default()
    };

    assert_eq!(
        status(&resends::bulk(&agent, &since, None, true).await.unwrap_err()),
        422
    );
    // Someone in the app picks any filter, as the source page always has.
    resends::bulk(&Actor::session(user), &since, None, true).await?;

    Ok(())
}

#[laravel::test]
async fn actions_log_who_acted_and_how(_app: Application) -> laravel::Result<()> {
    let _http = fake_apps();
    let user = User::factory().member().create().await?;
    let token = create!(ApiToken {
        user_id: user.id,
        name: "Claude",
        token_hash: ApiToken::hash("unm_test"),
    })
    .await?;
    let (source, webhook) = half_failed().await?;

    resends::one(&Actor::session(user.clone()), &webhook, None).await?;
    let agent = Actor::new(
        user.clone(),
        Via::ApiToken {
            id: token.id,
            name: token.name.clone(),
        },
    );
    let on_source = Filters {
        source_id: Some(source.id),
        ..failed()
    };
    resends::bulk(&agent, &on_source, None, false).await?;

    let entries = AuditEntry::query().order_by(AuditEntry::id).get().await?;
    assert_eq!(entries.len(), 2);
    assert_eq!(
        (entries[0].action, entries[0].via, entries[0].via_id),
        (AuditAction::WebhookResent, AuditVia::Session, None)
    );
    assert_eq!(
        (entries[1].action, entries[1].via, entries[1].via_id),
        (AuditAction::WebhooksResent, AuditVia::ApiToken, Some(token.id.uuid()))
    );
    assert_eq!(
        entries[1].sentence(),
        format!("{}, via Claude, resent 1 webhook from {}.", user.email, source.name)
    );

    Ok(())
}

#[laravel::test]
async fn a_token_made_while_its_owner_becomes_a_viewer_is_refused(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    // The request was signed in as a member; an admin made them a viewer before its token was saved.
    let mut demoted = member.clone();
    update!(demoted { role: Role::Viewer }).await?;

    app.post("/tokens")
        .acting_as(&member)
        .form([("name", "My laptop")])
        .await
        .assert_forbidden();
    app.assert_database_count("api_tokens", 0).await;

    Ok(())
}
