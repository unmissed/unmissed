use std::time::Duration;

use app::actions::webhooks;
use app::models::{
    Alert, AlertKind, ApiToken, Delivery, DeliveryStatus, Destination, Invite, Role, SignatureScheme, Source, User,
    Webhook,
};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

async fn source() -> laravel::Result<(Source, Destination)> {
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let destination = Destination::first_where(Destination::source_id.eq(source.id))
        .await?
        .expect("the source forwards somewhere");

    Ok((source, destination))
}

async fn log_in(app: &Application, user: &User) -> TestResponse {
    let response = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    response.assert_authenticated();

    response
}

async fn set_role(user: &User, role: Role) -> laravel::Result<()> {
    let mut user = user.clone();
    update!(user { role: role }).await?;

    Ok(())
}

async fn fail(webhook: &Webhook) -> laravel::Result<()> {
    let mut delivery = Delivery::first_where(Delivery::webhook_id.eq(webhook.id))
        .await?
        .expect("the webhook is forwarded");
    update!(delivery {
        status: DeliveryStatus::Failed
    })
    .await?;

    Ok(())
}

async fn token_for(app: &Application, user: &User) -> laravel::Result<String> {
    let page = app
        .post("/tokens")
        .acting_as(user)
        .form([("name", "My laptop")])
        .await
        .assert_inertia();

    Ok(serde_json::to_value(page.page())?["flash"]["token"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

#[laravel::test]
async fn members_cant_change_sources_or_destinations(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let (source, destination) = source().await?;
    let destination_form = [("url", "https://other.test/webhooks")];

    app.get("/sources/create").acting_as(&member).await.assert_forbidden();
    app.post("/sources")
        .acting_as(&member)
        .form([("name", "Stripe"), ("forward_url", "https://app.test/stripe")])
        .await
        .assert_forbidden();
    app.get(format!("/sources/{}/edit", source.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.patch(format!("/sources/{}", source.id))
        .acting_as(&member)
        .form([("name", "Renamed")])
        .await
        .assert_forbidden();
    app.delete(format!("/sources/{}", source.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&member)
        .form(destination_form)
        .await
        .assert_forbidden();
    app.patch(format!("/destinations/{}", destination.id))
        .acting_as(&member)
        .form(destination_form)
        .await
        .assert_forbidden();
    app.delete(format!("/destinations/{}", destination.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    app.assert_model_exists(&source).await;
    app.assert_database_count("sources", 1).await;
    app.assert_database_count("destinations", 1).await;
    app.assert_database_has("destinations", json!({ "url": "https://app.test/webhooks" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn members_cant_see_or_change_alerts(app: Application) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let member = User::factory().member().create().await?;
    let alert = create!(Alert {
        kind: AlertKind::Webhook,
        target: "https://alerts.test/secret-hook",
    })
    .await?;

    app.get("/alerts").acting_as(&member).await.assert_forbidden();
    app.post("/alerts")
        .acting_as(&member)
        .form([("kind", "email"), ("target", "ops@example.com")])
        .await
        .assert_forbidden();
    app.delete(format!("/alerts/{}", alert.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.post(format!("/alerts/{}/pings", alert.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    app.assert_database_count("alerts", 1).await;
    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn members_cant_change_the_team(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let teammate = User::factory().member().create().await?;
    let invite = create!(Invite {
        email: "sam@example.com",
        token_hash: Invite::hash("token"),
        expires_at: laravel::now().timestamp().plus(1.days()),
    })
    .await?;

    app.post("/invites")
        .acting_as(&member)
        .form([("email", "kim@example.com")])
        .await
        .assert_forbidden();
    app.delete(format!("/invites/{}", invite.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.delete(format!("/users/{}", teammate.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    for user in [&admin, &teammate, &member] {
        app.patch(format!("/users/{}", user.id))
            .acting_as(&member)
            .form([("role", "admin")])
            .await
            .assert_forbidden();
    }

    app.assert_database_count("invites", 1).await;
    app.assert_database_count("users", 3).await;
    app.assert_database_has("users", json!({ "id": member.id, "role": "member" }))
        .await;
    app.assert_database_has("users", json!({ "id": teammate.id, "role": "member" }))
        .await;

    app.get("/team")
        .acting_as(&member)
        .await
        .assert_inertia()
        .component("Team/Index")
        .has_count("users", 3)
        .has_count("invites", 1);

    Ok(())
}

#[laravel::test]
async fn members_see_replay_and_resend_webhooks(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let (source, _) = source().await?;
    let webhook = webhooks::receive(&source, "POST", vec![], br#"{"type":"invoice.paid"}"#.to_vec()).await?;
    let other = webhooks::receive(&source, "POST", vec![], br#"{"type":"invoice.sent"}"#.to_vec()).await?;
    fail(&webhook).await?;
    fail(&other).await?;

    app.get("/sources")
        .acting_as(&member)
        .await
        .assert_inertia()
        .has_count("sources", 1);
    app.get(format!("/sources/{}?q=invoice", source.id))
        .acting_as(&member)
        .await
        .assert_inertia()
        .has_count("events", 2);
    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&member)
        .await
        .assert_inertia()
        .component("Webhooks/Show");

    app.post(format!("/webhooks/{}/resends", webhook.id))
        .acting_as(&member)
        .await
        .assert_redirect();
    app.assert_database_count("deliveries", 3).await;
    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&member)
        .await
        .assert_redirect();
    app.assert_database_count("deliveries", 4).await;

    Ok(())
}

#[laravel::test]
async fn only_admins_forward_webhooks_that_failed_their_signature_check(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let (mut source, _) = source().await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Github),
        signing_secret: Some(Source::seal("inbound-secret")?),
    })
    .await?;
    let forged = webhooks::receive(&source, "POST", vec![], br#"{"type":"refund"}"#.to_vec()).await?;
    assert!(forged.rejection.is_some());

    app.post(format!("/webhooks/{}/resends", forged.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.post(format!("/sources/{}/replays?status=rejected", source.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.assert_database_count("deliveries", 0).await;

    app.post(format!("/webhooks/{}/resends", forged.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.assert_database_count("deliveries", 1).await;

    // Once forwarded and failed, it still isn't a member's to send again.
    fail(&forged).await?;
    app.post(format!("/sources/{}/replays?status=failed", source.id))
        .acting_as(&member)
        .await
        .assert_redirect();
    app.assert_database_count("deliveries", 1).await;

    Ok(())
}

#[laravel::test]
async fn members_manage_their_own_tokens(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let token = token_for(&app, &member).await?;
    assert!(token.starts_with("unm_"));

    app.get("/tokens")
        .acting_as(&member)
        .await
        .assert_inertia()
        .has_count("tokens", 1);

    let saved = ApiToken::query().first_or_fail().await?;
    app.delete(format!("/tokens/{}", saved.id))
        .acting_as(&member)
        .await
        .assert_redirect_to("/tokens");
    app.assert_database_count("api_tokens", 0).await;

    Ok(())
}

#[laravel::test]
async fn admins_promote_and_demote_and_it_applies_on_the_next_request(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let sam = User::factory().member().create().await?;
    let session = log_in(&app, &sam).await;

    app.get("/sources/create")
        .with_cookies_from(&session)
        .await
        .assert_forbidden();

    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "admin")])
        .await
        .assert_redirect_to("/team");
    app.assert_database_has("users", json!({ "id": sam.id, "role": "admin" }))
        .await;
    app.get("/sources/create").with_cookies_from(&session).await.assert_ok();

    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "member")])
        .await
        .assert_redirect_to("/team");
    app.assert_database_has("users", json!({ "id": sam.id, "role": "member" }))
        .await;
    app.get("/sources/create")
        .with_cookies_from(&session)
        .await
        .assert_forbidden();

    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "owner")])
        .await
        .assert_invalid(&["role"]);

    Ok(())
}

#[laravel::test]
async fn admins_cant_change_their_own_role(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    User::factory().create().await?;

    app.patch(format!("/users/{}", admin.id))
        .acting_as(&admin)
        .form([("role", "member")])
        .await
        .assert_redirect_to("/team");
    app.assert_database_has("users", json!({ "id": admin.id, "role": "admin" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_demoted_admin_cant_demote_or_remove_anyone_on_their_way_out(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let sam = User::factory().create().await?;
    let kim = User::factory().member().create().await?;

    // Sam's requests were already on their way, past the role check, when Sam was demoted.
    set_role(&sam, Role::Member).await?;

    app.patch(format!("/users/{}", admin.id))
        .acting_as(&sam)
        .form([("role", "member")])
        .await
        .assert_forbidden();
    app.patch(format!("/users/{}", kim.id))
        .acting_as(&sam)
        .form([("role", "admin")])
        .await
        .assert_forbidden();
    app.delete(format!("/users/{}", admin.id))
        .acting_as(&sam)
        .await
        .assert_forbidden();

    app.assert_database_has("users", json!({ "id": admin.id, "role": "admin" }))
        .await;
    app.assert_database_has("users", json!({ "id": kim.id, "role": "member" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_last_admin_cant_be_demoted_or_removed(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;

    app.patch(format!("/users/{}", admin.id))
        .acting_as(&admin)
        .form([("role", "member")])
        .await
        .assert_redirect_to("/team");
    app.delete(format!("/users/{}", admin.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/team");
    app.patch(format!("/users/{}", admin.id))
        .acting_as(&member)
        .form([("role", "member")])
        .await
        .assert_forbidden();
    app.delete(format!("/users/{}", admin.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    app.assert_database_has("users", json!({ "id": admin.id, "role": "admin" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn tokens_act_with_their_owners_current_role(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let admin = User::factory().create().await?;
    let (source, _) = source().await?;
    let member_token = token_for(&app, &member).await?;
    let admin_token = token_for(&app, &admin).await?;
    set_role(&admin, Role::Member).await?;

    for token in [&member_token, &admin_token] {
        app.get("/api/sources")
            .token(token)
            .await
            .assert_ok()
            .assert_json_count(1);

        // A refused stream answers at once; an open one waits for webhooks until the CLI leaves.
        let stream = app.get(format!("/api/sources/{}/stream", source.id)).token(token);
        assert!(
            tokio::time::timeout(Duration::from_millis(500), stream).await.is_err(),
            "the stream stays open"
        );
    }

    Ok(())
}

#[laravel::test]
async fn pages_know_the_signed_in_role(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;

    app.get("/sources")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("auth.user.role", "admin");
    app.get("/sources")
        .acting_as(&member)
        .await
        .assert_inertia()
        .equals("auth.user.role", "member");

    Ok(())
}
