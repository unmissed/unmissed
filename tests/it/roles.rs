use std::time::Duration;

use app::actions::webhooks;
use app::http::handlers::api::sources::stream::StreamedWebhook;
use app::models::{
    Alert, AlertKind, ApiToken, Connection, Delivery, DeliveryStatus, Destination, FilterOn, Invite, Role,
    SignatureScheme, Source, User, Webhook,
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
    let destination = source.destinations().await?.remove(0);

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
    app.patch(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&member)
        .form(destination_form)
        .await
        .assert_forbidden();
    app.delete(format!("/sources/{}/destinations/{}", source.id, destination.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    assert!(Source::find(source.id).await?.is_some());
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
        name: "Ops",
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
    app.put(format!("/alerts/{}", alert.id))
        .acting_as(&member)
        .form([("kind", "email"), ("target", "member@example.com")])
        .await
        .assert_forbidden();
    app.post(format!("/alerts/{}/pause", alert.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.delete(format!("/alerts/{}/pause", alert.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.post("/alert-tests")
        .acting_as(&member)
        .form([("kind", "email"), ("target", "ops@example.com")])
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
    app.assert_database_has("users", json!({ "id": member.id.uuid(), "role": "member" }))
        .await;
    app.assert_database_has("users", json!({ "id": teammate.id.uuid(), "role": "member" }))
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
    app.assert_database_has("users", json!({ "id": sam.id.uuid(), "role": "admin" }))
        .await;
    app.get("/sources/create").with_cookies_from(&session).await.assert_ok();

    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "member")])
        .await
        .assert_redirect_to("/team");
    app.assert_database_has("users", json!({ "id": sam.id.uuid(), "role": "member" }))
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
    app.assert_database_has("users", json!({ "id": admin.id.uuid(), "role": "admin" }))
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

    app.assert_database_has("users", json!({ "id": admin.id.uuid(), "role": "admin" }))
        .await;
    app.assert_database_has("users", json!({ "id": kim.id.uuid(), "role": "member" }))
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

    app.assert_database_has("users", json!({ "id": admin.id.uuid(), "role": "admin" }))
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
        app.get("/api/v1/sources")
            .token(token)
            .await
            .assert_ok()
            .assert_json_count(1);

        // A refused stream answers at once; an open one waits for webhooks until the CLI leaves.
        let stream = app.get(format!("/api/v1/sources/{}/stream", source.id)).token(token);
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

/// Routes a viewer may still write to: their own sign-in, password and leftover tokens, and the
/// pages for people who aren't signed in, which send a signed-in viewer home.
const VIEWER_WRITES: &[&str] = &[
    "/setup",
    "/login",
    "/join",
    "/forgot-password",
    "/reset-password",
    "/password",
    "/tokens/{api_token}",
    "/connected-apps/{oauth_grant}",
    "/oauth/authorize",
    "/oauth/token",
    // Revoking needs a token, which only disconnects its own app: tests/oauth.rs.
    "/oauth/revoke",
    "/logout",
    "/in/{source:token}",
    "/broadcasting/auth",
    "/{fallback}",
    // Each tool checks the role itself: tests/mcp.rs.
    "/mcp",
];

#[laravel::test]
async fn viewers_are_refused_on_every_write_route(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;
    let teammate = User::factory().member().create().await?;
    let (source, destination) = source().await?;
    let webhook = webhooks::receive(&source, "POST", vec![], br#"{"type":"invoice.paid"}"#.to_vec()).await?;
    fail(&webhook).await?;
    let alert = create!(Alert {
        name: "Ops",
        kind: AlertKind::Webhook,
        target: "https://alerts.test/hook",
    })
    .await?;
    let invite = create!(Invite {
        email: "sam@example.com",
        token_hash: Invite::hash("token"),
        expires_at: laravel::now().timestamp().plus(1.days()),
    })
    .await?;
    let ids = [
        ("{source}", source.id.to_string()),
        ("{destination}", destination.id.to_string()),
        ("{webhook}", webhook.id.to_string()),
        ("{alert}", alert.id.to_string()),
        ("{invite}", invite.id.to_string()),
        ("{user}", teammate.id.to_string()),
    ];

    let mut checked = 0;
    for route in app.routes().iter() {
        let Some(method) = route
            .methods
            .iter()
            .find(|method| !["GET", "HEAD"].contains(&method.as_str()))
        else {
            continue;
        };
        if VIEWER_WRITES.iter().any(|uri| route.uri.ends_with(uri)) || route.uri.starts_with("/_workflow") {
            continue;
        }
        let uri = ids
            .iter()
            .fold(route.uri.clone(), |uri, (name, id)| uri.replace(name, id));
        let method = if method == "ANY" { "POST" } else { method };

        let response = app
            .request(method.parse().expect("a method"), format!("{uri}?status=failed"))
            .acting_as(&viewer)
            .form([("role", "admin"), ("name", "Mine"), ("url", "https://evil.test")])
            .await;
        assert_eq!(response.status(), 403, "{method} {uri} lets a viewer through");
        checked += 1;
    }
    assert!(checked >= 19, "only {checked} write routes were checked");

    app.assert_database_count("deliveries", 1).await;
    app.assert_database_count("sources", 1).await;
    app.assert_database_count("destinations", 1).await;
    app.assert_database_count("alerts", 1).await;
    app.assert_database_count("invites", 1).await;
    app.assert_database_count("api_tokens", 0).await;
    app.assert_database_has("users", json!({ "id": viewer.id.uuid(), "role": "viewer" }))
        .await;
    app.assert_database_has("users", json!({ "id": teammate.id.uuid(), "role": "member" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn viewers_see_sources_webhooks_and_attempts(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;
    let (source, destination) = source().await?;
    let webhook = webhooks::receive(&source, "POST", vec![], br#"{"type":"invoice.paid"}"#.to_vec()).await?;
    webhooks::receive(&source, "POST", vec![], br#"{"type":"invoice.sent"}"#.to_vec()).await?;
    fail(&webhook).await?;

    app.get("/sources")
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .has_count("sources", 1)
        .equals("sources.0.receiving_url", None::<String>)
        .missing("sources.0.token");
    app.get(format!("/sources/{}?q=invoice", source.id))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .has_count("events", 2)
        .equals("receiving_url", None::<String>)
        .missing("source.token");
    app.get(format!("/sources/{}?status=failed", source.id))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .has_count("events", 1);
    app.get(format!("/webhooks/{}", webhook.id))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .component("Webhooks/Show")
        .has_count("deliveries", 1)
        .missing("source.token");
    app.get(format!("/destinations/{}", destination.id))
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .component("Destinations/Show");
    app.get("/destinations").acting_as(&viewer).await.assert_ok();
    app.get("/team").acting_as(&viewer).await.assert_ok();

    // Members still get the receiving URL to give their provider.
    let member = User::factory().member().create().await?;
    app.get(format!("/sources/{}", source.id))
        .acting_as(&member)
        .await
        .assert_inertia()
        .satisfies("receiving_url", |url: String| {
            url.ends_with(&format!("/in/{}", source.token))
        });

    Ok(())
}

#[laravel::test]
async fn only_admins_see_a_filter_on_a_credential(app: Application) -> laravel::Result<()> {
    let (source, destination) = source().await?;
    let mut connection = Connection::query()
        .filter(Connection::source_id.eq(source.id))
        .first_or_fail()
        .await?;
    update!(connection {
        filter_on: Some(FilterOn::Header),
        filter_field: Some("X-Api-Key".to_owned()),
        filter_values: Some("sk_live_123".to_owned()),
    })
    .await?;
    let other = Source::factory().create().await?;
    let mut plain = other.connect(&destination).await?;
    update!(plain {
        filter_on: Some(FilterOn::Body),
        filter_field: Some("type".to_owned()),
        filter_values: Some("push".to_owned()),
    })
    .await?;

    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let viewer = User::factory().viewer().create().await?;
    for (user, shown) in [(&admin, "sk_live_123"), (&member, "hidden"), (&viewer, "hidden")] {
        for page in [
            format!("/sources/{}", source.id),
            format!("/sources/{}/destinations", source.id),
        ] {
            let response = app.get(&page).acting_as(user).await;
            if shown == "hidden" {
                assert!(!response.text().contains("sk_live_123"), "{page}: {}", response.text());
            }
            response
                .assert_inertia()
                .equals("destinations.0.filter_field", "X-Api-Key")
                .equals("destinations.0.filter_values", shown);
        }
        app.get(format!("/sources/{}/destinations", other.id))
            .acting_as(user)
            .await
            .assert_inertia()
            .equals("destinations.0.filter_values", "push");
    }
    app.get(format!("/sources/{}/edit", source.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("destinations.0.filter_values", "sk_live_123");

    // An admin saves the values the page showed them, and can change them.
    for values in ["sk_live_123", "sk_live_456"] {
        app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
            .acting_as(&admin)
            .form([
                ("url", "https://app.test/webhooks"),
                ("filter_on", "header"),
                ("filter_field", "X-Api-Key"),
                ("filter_values", values),
            ])
            .await
            .assert_redirect();
        assert_eq!(
            Connection::find_or_fail(connection.id).await?.filter_values.as_deref(),
            Some(values)
        );
    }

    // Members and viewers can't change a filter, so they never send the hidden values back.
    for user in [&member, &viewer] {
        app.put(format!("/sources/{}/destinations/{}", source.id, destination.id))
            .acting_as(user)
            .form([
                ("url", "https://app.test/webhooks"),
                ("filter_on", "header"),
                ("filter_field", "X-Api-Key"),
                ("filter_values", "hidden"),
            ])
            .await
            .assert_forbidden();
    }
    assert_eq!(
        Connection::find_or_fail(connection.id).await?.filter_values.as_deref(),
        Some("sk_live_456")
    );

    Ok(())
}

#[laravel::test]
async fn a_filter_on_a_renamed_secret_header_stays_hidden(app: Application) -> laravel::Result<()> {
    let (mut source, _) = source().await?;
    update!(source {
        signature_scheme: Some(SignatureScheme::Supabase),
        signing_secret: Some(Source::seal("a-long-random-value")?),
        signature_header: Some("X-Inbound".to_owned()),
    })
    .await?;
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
    update!(source {
        signature_header: Some("X-Other".to_owned())
    })
    .await?;

    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let viewer = User::factory().viewer().create().await?;
    for (user, shown) in [
        (&admin, "a-long-random-value"),
        (&member, "hidden"),
        (&viewer, "hidden"),
    ] {
        app.get(format!("/sources/{}/destinations", source.id))
            .acting_as(user)
            .await
            .assert_inertia()
            .equals("destinations.0.filter_values", shown);
    }

    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: admin.id,
        name: "Claude",
        token_hash: ApiToken::hash(&token),
    })
    .await?;
    app.get(format!("/api/v1/sources/{}", source.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("destinations.0.filter_values", "hidden");

    Ok(())
}

#[laravel::test]
async fn only_admins_see_credential_headers_on_a_webhook(app: Application) -> laravel::Result<()> {
    let (source, _) = source().await?;
    let headers = vec![
        ("content-type".to_owned(), "application/json".to_owned()),
        ("x-api-key".to_owned(), "sk_live_123".to_owned()),
        ("authorization".to_owned(), "Bearer tok_456".to_owned()),
        ("cookie".to_owned(), "session=abc789".to_owned()),
    ];
    let webhook = webhooks::receive(&source, "POST", headers.clone(), b"{}".to_vec()).await?;
    let hidden = |name: &str| (name.to_owned(), "hidden".to_owned());
    let masked = vec![
        headers[0].clone(),
        hidden("x-api-key"),
        hidden("authorization"),
        hidden("cookie"),
    ];

    let admin = User::factory().create().await?;
    let member = User::factory().member().create().await?;
    let viewer = User::factory().viewer().create().await?;
    for (user, shown) in [(&admin, &headers), (&member, &masked), (&viewer, &masked)] {
        let response = app.get(format!("/webhooks/{}", webhook.id)).acting_as(user).await;
        if shown == &masked {
            for secret in ["sk_live_123", "tok_456", "abc789"] {
                assert!(!response.text().contains(secret), "{}", response.text());
            }
        }
        response
            .assert_inertia()
            .equals("headers", shown)
            .missing("webhook.headers");
    }

    // unmissed listen still forwards the real headers to the local app.
    let streamed = StreamedWebhook::new(Webhook::find_or_fail(webhook.id).await?, None);
    assert_eq!(streamed.headers, headers);

    Ok(())
}

#[laravel::test]
async fn viewers_see_how_to_sign_in_to_the_cli_but_cant_make_tokens_or_listen(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().viewer().create().await?;
    let (source, _) = source().await?;

    app.get("/tokens")
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .component("Tokens/Index")
        .has_count("tokens", 0);
    app.post("/tokens")
        .acting_as(&viewer)
        .form([("name", "My laptop")])
        .await
        .assert_forbidden();
    app.assert_database_count("api_tokens", 0).await;

    // A token made before they were a viewer, in case one slips past the role change.
    let token = ApiToken::new_token();
    create!(ApiToken {
        user_id: viewer.id,
        name: "Old laptop",
        token_hash: ApiToken::hash(&token),
    })
    .await?;

    app.get(format!("/api/v1/sources/{}/stream", source.id))
        .token(&token)
        .await
        .assert_forbidden()
        .assert_json_path("message", "Viewers can only look. Ask an admin to make you a member.");

    Ok(())
}

#[laravel::test]
async fn admins_invite_viewers_and_change_teammates_to_and_from_viewer(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let sam = User::factory().member().create().await?;
    let token = token_for(&app, &sam).await?;

    app.post("/invites")
        .acting_as(&admin)
        .form([("email", "kim@example.com"), ("role", "viewer")])
        .await
        .assert_redirect_to("/team");
    app.assert_database_has("invites", json!({ "email": "kim@example.com", "role": "viewer" }))
        .await;

    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "viewer")])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", format!("{} is now a viewer.", sam.email));
    app.assert_database_has("users", json!({ "id": sam.id.uuid(), "role": "viewer" }))
        .await;
    // Their tokens go with the role, so making them a member again doesn't wake an old laptop.
    app.assert_database_count("api_tokens", 0).await;
    app.get("/api/v1/sources").token(&token).await.assert_status(401);

    app.patch(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .form([("role", "admin")])
        .await
        .assert_redirect_to("/team");
    app.assert_database_has("users", json!({ "id": sam.id.uuid(), "role": "admin" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_last_admin_cant_become_a_viewer(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let viewer = User::factory().viewer().create().await?;

    app.patch(format!("/users/{}", admin.id))
        .acting_as(&admin)
        .form([("role", "viewer")])
        .await
        .assert_redirect_to("/team");
    app.patch(format!("/users/{}", admin.id))
        .acting_as(&viewer)
        .form([("role", "viewer")])
        .await
        .assert_forbidden();

    app.assert_database_has("users", json!({ "id": admin.id.uuid(), "role": "admin" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_listening_cli_stops_when_its_owner_becomes_a_viewer(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;
    let (source, _) = source().await?;
    let token = token_for(&app, &member).await?;

    let stream = tokio::time::timeout(
        Duration::from_secs(5),
        app.get(format!("/api/v1/sources/{}/stream", source.id)).token(&token),
    );
    let demote = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        set_role(&member, Role::Viewer).await?;
        app.travel(16.seconds());
        Ok::<_, laravel::Error>(())
    };
    let (stream, demoted) = tokio::join!(stream, demote);
    demoted?;

    stream.expect("the stream ends once its owner is a viewer").assert_ok();

    Ok(())
}
