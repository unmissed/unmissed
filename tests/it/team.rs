use app::models::{Invite, Role, Source, User};
use laravel::http::client;
use laravel::mail::{self, Message};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// With a mail provider set up. The key never reaches Resend: each test fakes mail or the HTTP
/// client.
fn app_with_mail() -> Application {
    app::testing::configure()
        .with_envs([("MAIL_MAILER", "resend"), ("RESEND_API_KEY", "re_test")])
        .create()
}

fn token_in(link: &str) -> String {
    link.split("/join?token=").nth(1).unwrap_or_default().to_owned()
}

async fn join(app: &Application, token: &str) {
    app.post(format!("/join?token={token}"))
        .form([
            ("password", "correct-horse-battery"),
            ("password_confirmation", "correct-horse-battery"),
        ])
        .await
        .assert_redirect_to("/");
}

async fn teammate(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn invite(app: &Application, by: &User, email: &str) -> laravel::Result<String> {
    invite_as(app, by, email, &[]).await
}

async fn invite_as(app: &Application, by: &User, email: &str, role: &[(&str, &str)]) -> laravel::Result<String> {
    let mail = mail::fake();

    let page = app
        .post("/invites")
        .acting_as(by)
        .form([("email", email)].iter().chain(role).collect::<Vec<_>>())
        .follow_redirects()
        .await
        .assert_inertia();
    page.flash("invite_email", email.to_lowercase())
        .flash("toast", "Invite created. Send them the link.");

    // Without a mail provider the link is only shown to copy, never written to the log...
    mail.assert_nothing_sent();

    let link = serde_json::to_value(page.page())?["flash"]["invite_link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(link.contains("/join?token="), "the team page shows the invite link");

    Ok(token_in(&link))
}

/// Invites with a mail provider set up, and returns the token from the email.
async fn invite_by_email(app: &Application, by: &User, email: &str, role: &[(&str, &str)]) -> laravel::Result<String> {
    let mail = mail::fake();

    app.post("/invites")
        .acting_as(by)
        .form([("email", email)].iter().chain(role).collect::<Vec<_>>())
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("invite_link")
        .missing_flash("invite_email")
        .flash("toast", format!("Invite emailed. Only {email} can use it."));

    let sent = mail.sent::<Message>();
    assert_eq!(sent.len(), 1, "one invite email is sent");
    assert!(sent[0].has_to(email), "the invite goes to the invited address");

    Ok(token_in(sent[0].text().unwrap_or_default()))
}

#[laravel::test]
async fn an_invited_teammate_sets_a_password_and_joins_as_a_member(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = invite(&app, &admin, "Sam@Example.com").await?;

    app.get(format!("/join?token={token}"))
        .await
        .assert_inertia()
        .component("auth/Join")
        .equals("email", "sam@example.com")
        .equals("role", "member");

    app.post(format!("/join?token={token}"))
        .form([
            ("password", "correct-horse-battery"),
            ("password_confirmation", "correct-horse-battery"),
            // The invite decides the role, not the form.
            ("role", "admin"),
        ])
        .await
        .assert_redirect_to("/")
        .assert_authenticated();

    let sam = User::query()
        .filter(User::email.eq("sam@example.com"))
        .first_or_fail()
        .await?;
    assert_eq!(sam.role, Role::Member);
    app.assert_database_count("invites", 0).await;
    app.get("/team")
        .acting_as(&sam)
        .await
        .assert_inertia()
        .has_count("users", 2);

    app.get(format!("/join?token={token}"))
        .await
        .assert_inertia()
        .equals("email", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn invites_expire_and_can_be_replaced_or_cancelled(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let first = invite(&app, &admin, "sam@example.com").await?;
    let second = invite(&app, &admin, "sam@example.com").await?;

    app.get(format!("/join?token={first}"))
        .await
        .assert_inertia()
        .equals("email", serde_json::Value::Null);
    app.assert_database_count("invites", 1).await;

    app.travel(8.days());
    app.post(format!("/join?token={second}"))
        .form([
            ("password", "correct-horse-battery"),
            ("password_confirmation", "correct-horse-battery"),
        ])
        .await
        .assert_invalid(&["password"]);
    app.assert_database_missing("users", json!({ "email": "sam@example.com" }))
        .await;

    let third = invite(&app, &admin, "sam@example.com").await?;
    let pending = Invite::query().first_or_fail().await?;
    app.delete(format!("/invites/{}", pending.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/team");
    app.get(format!("/join?token={third}"))
        .await
        .assert_inertia()
        .equals("email", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn an_admin_invite_joins_as_an_admin_and_inviting_again_replaces_the_role(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    invite_as(&app, &admin, "sam@example.com", &[("role", "admin")]).await?;
    app.assert_database_has("invites", json!({ "email": "sam@example.com", "role": "admin" }))
        .await;

    let token = invite(&app, &admin, "sam@example.com").await?;
    app.assert_database_count("invites", 1).await;
    app.assert_database_has("invites", json!({ "email": "sam@example.com", "role": "member" }))
        .await;

    let kim = invite_as(&app, &admin, "kim@example.com", &[("role", "admin")]).await?;
    app.get(format!("/join?token={kim}"))
        .await
        .assert_inertia()
        .equals("role", "admin");
    app.post(format!("/join?token={kim}"))
        .form([
            ("password", "correct-horse-battery"),
            ("password_confirmation", "correct-horse-battery"),
        ])
        .await
        .assert_redirect_to("/");
    app.assert_database_has("users", json!({ "email": "kim@example.com", "role": "admin" }))
        .await;

    app.get(format!("/join?token={token}"))
        .await
        .assert_inertia()
        .equals("role", "member");

    Ok(())
}

#[laravel::test]
async fn existing_teammates_are_not_invited_again(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;

    app.post("/invites")
        .acting_as(&admin)
        .form([("email", admin.email.as_str())])
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

#[laravel::test]
async fn teammates_can_be_removed_but_not_yourself(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let sam = User::factory().create().await?;

    app.delete(format!("/users/{}", admin.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/team");
    app.assert_database_has("users", json!({ "id": admin.id.uuid() })).await;

    app.delete(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/team");
    app.assert_database_missing("users", json!({ "id": sam.id.uuid() }))
        .await;

    app.get("/team").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn invite_tokens_stay_out_of_paths_and_referrers(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = invite(&app, &admin, "sam@example.com").await?;

    app.get(format!("/join?token={token}"))
        .await
        .assert_header("referrer-policy", "same-origin");

    Ok(())
}

#[laravel::test]
async fn a_removed_teammate_cant_remove_anyone_on_their_way_out(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let sam = User::factory().create().await?;

    app.delete(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/team");

    // Sam's request to remove the admin was already on its way.
    app.delete(format!("/users/{}", admin.id))
        .acting_as(&sam)
        .await
        .assert_forbidden();
    app.assert_database_has("users", json!({ "id": admin.id.uuid() })).await;

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn an_emailed_invite_stays_in_their_inbox_and_joining_confirms_their_email(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = invite_by_email(&app, &admin, "sam@example.com", &[]).await?;

    assert!(Invite::query().first_or_fail().await?.emailed_at.is_some());

    join(&app, &token).await;

    assert!(teammate("sam@example.com").await?.email_verified_at.is_some());

    Ok(())
}

#[laravel::test]
async fn without_mail_the_link_is_shown_to_copy_and_the_joiner_is_unconfirmed(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let token = invite(&app, &admin, "sam@example.com").await?;

    assert!(Invite::query().first_or_fail().await?.emailed_at.is_none());

    join(&app, &token).await;

    assert!(teammate("sam@example.com").await?.email_verified_at.is_none());

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn when_the_invite_email_fails_the_link_is_shown_instead(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let http = client::fake().with("api.resend.com/*", 500);

    let page = app
        .post("/invites")
        .acting_as(&admin)
        .form([("email", "sam@example.com")])
        .follow_redirects()
        .await
        .assert_inertia();
    page.flash("invite_email", "sam@example.com")
        .flash("toast", "The email didn't send. Send them the link instead.");

    http.assert_sent(|request| request.url().contains("api.resend.com"));
    assert!(Invite::query().first_or_fail().await?.emailed_at.is_none());

    let link = serde_json::to_value(page.page())?["flash"]["invite_link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    join(&app, &token_in(&link)).await;

    assert!(teammate("sam@example.com").await?.email_verified_at.is_none());

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn an_emailed_invite_replaced_by_a_link_keeps_nothing_from_the_first(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let emailed = invite_by_email(&app, &admin, "sam@example.com", &[("role", "admin")]).await?;

    let _http = client::fake().with("api.resend.com/*", 500);
    let page = app
        .post("/invites")
        .acting_as(&admin)
        .form([("email", "sam@example.com"), ("role", "member")])
        .follow_redirects()
        .await
        .assert_inertia();
    let link = serde_json::to_value(page.page())?["flash"]["invite_link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    app.post(format!("/join?token={emailed}"))
        .form([
            ("password", "correct-horse-battery"),
            ("password_confirmation", "correct-horse-battery"),
        ])
        .await
        .assert_invalid(&["password"]);
    join(&app, &token_in(&link)).await;

    let sam = teammate("sam@example.com").await?;
    assert_eq!(sam.role, Role::Member);
    assert!(sam.email_verified_at.is_none());

    Ok(())
}

fn app_on_https() -> Application {
    app::testing::configure()
        .with_envs([("APP_URL", "https://hooks.example.com")])
        .create()
}

#[laravel::test(app = app_on_https)]
async fn invite_links_always_use_the_public_address(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;

    let page = app
        .post("http://10.0.0.5:8080/invites")
        .acting_as(&admin)
        .form([("email", "sam@example.com")])
        .follow_redirects()
        .await
        .assert_inertia();
    let link = serde_json::to_value(page.page())?["flash"]["invite_link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    assert!(link.starts_with("https://hooks.example.com/join?token="), "{link}");

    Ok(())
}

#[laravel::test(app = app_on_https)]
async fn receiving_and_server_urls_always_use_the_public_address(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = Source::factory().create().await?;

    app.get(format!("http://10.0.0.5:8080/sources/{}/edit", source.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals(
            "receiving_url",
            format!("https://hooks.example.com/in/{}", source.token),
        );
    app.get("http://10.0.0.5:8080/tokens")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("server", "https://hooks.example.com");

    Ok(())
}

#[laravel::test]
async fn the_team_page_shows_how_each_invite_was_sent_but_not_who_confirmed_their_email(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    User::factory().member().unverified().create().await?;
    let expires_at = laravel::now().timestamp().plus(7.days());
    create!(Invite {
        email: "emailed@example.com",
        token_hash: Invite::hash("emailed"),
        expires_at,
        emailed_at: laravel::now(),
    })
    .await?;
    create!(Invite {
        email: "linked@example.com",
        token_hash: Invite::hash("linked"),
        expires_at,
    })
    .await?;

    app.get("/team")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .missing("users.1.verified")
        .equals("invites.0.email", "emailed@example.com")
        .equals("invites.0.emailed", true)
        .equals("invites.1.email", "linked@example.com")
        .equals("invites.1.emailed", false);

    Ok(())
}
