use app::models::{Role, User};
use laravel::mail::{self, Message};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

/// With a mail provider set up. The key never reaches Resend: each test fakes mail.
fn app_with_mail() -> Application {
    app::testing::configure()
        .with_envs([("MAIL_MAILER", "resend"), ("RESEND_API_KEY", "re_test")])
        .create()
}

/// The path and query of a reset link, which the test client requests on its own host.
fn path_of(link: &str) -> String {
    let start = link.find("/reset-password?").expect("a reset link");
    link[start..].split_whitespace().next().unwrap_or_default().to_owned()
}

async fn assert_logs_in(app: &Application, user: &User, password: &str) {
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", password)])
        .await
        .assert_authenticated_as(user);
}

async fn assert_cant_log_in(app: &Application, user: &User, password: &str) {
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", password)])
        .await
        .assert_guest();
}

/// Makes a reset link from the Team page as `admin`, with mail off, and returns its path.
async fn link_from_team_page(app: &Application, admin: &User, user: &User) -> laravel::Result<String> {
    let page = app
        .post(format!("/users/{}/password-resets", user.id))
        .acting_as(admin)
        .follow_redirects()
        .await
        .assert_inertia();
    page.flash("reset_email", user.email.as_str())
        .flash("toast", "Reset link made. Send it to them.");

    let link = serde_json::to_value(page.page())?["flash"]["reset_link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    assert!(
        link.starts_with(&format!("{app_url}/reset-password?token=")),
        "the link is on APP_URL with the token in the query string: {link}"
    );

    Ok(path_of(&link))
}

async fn reset(app: &Application, path: &str, password: &str) -> TestResponse {
    app.post(path)
        .form([("password", password), ("password_confirmation", password)])
        .await
}

#[laravel::test]
async fn you_can_change_your_password_with_your_current_one(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "old-password" }).await?;

    app.get("/password/edit")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Password/Edit");

    app.put("/password")
        .acting_as(&user)
        .form([
            ("current_password", "not-my-password"),
            ("password", "new-password-1"),
            ("password_confirmation", "new-password-1"),
        ])
        .await
        .assert_invalid(&["current_password"]);

    app.put("/password")
        .acting_as(&user)
        .form([
            ("current_password", "old-password"),
            ("password", "new-password-1"),
            ("password_confirmation", "new-password-1"),
        ])
        .await
        .assert_redirect_contains("/password/edit");

    assert_cant_log_in(&app, &user, "old-password").await;
    assert_logs_in(&app, &user, "new-password-1").await;

    Ok(())
}

#[laravel::test]
async fn without_mail_forgot_password_points_to_an_admin(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    app.get("/forgot-password")
        .await
        .assert_inertia()
        .component("auth/ForgotPassword")
        .equals("mail", false);

    app.post("/forgot-password")
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect_contains("/forgot-password");

    mail.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn a_forgotten_password_is_reset_from_the_emailed_link(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = create!(User::factory() { password: "old-password" }).await?;

    app.get("/forgot-password").await.assert_inertia().equals("mail", true);

    let status = "If that email is on the team, a reset link is on its way.";
    for email in [user.email.as_str(), "nobody@example.com"] {
        app.post("/forgot-password")
            .form([("email", email)])
            .follow_redirects()
            .await
            .assert_inertia()
            .equals("status", status);
    }

    let sent = mail.sent::<Message>();
    assert_eq!(sent.len(), 1, "only the address on the team gets an email");
    assert!(sent[0].has_to(&user.email));
    let path = path_of(sent[0].text().unwrap_or_default());

    app.get(&path)
        .await
        .assert_inertia()
        .component("auth/ResetPassword")
        .equals("email", user.email.as_str());

    reset(&app, &path, "new-password-1")
        .await
        .assert_redirect_contains("/sources")
        .assert_authenticated_as(&user);

    assert_logs_in(&app, &user, "new-password-1").await;
    assert_cant_log_in(&app, &user, "old-password").await;

    // The link works once.
    app.get(&path).await.assert_inertia().equals("email", Value::Null);
    reset(&app, &path, "another-password").await.assert_invalid(&["email"]);
    assert_logs_in(&app, &user, "new-password-1").await;

    Ok(())
}

#[laravel::test]
async fn a_made_up_reset_link_does_nothing(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "old-password" }).await?;
    let path = format!("/reset-password?token=guess&email={}", user.email);

    app.get(&path).await.assert_inertia().equals("email", Value::Null);
    reset(&app, &path, "new-password-1")
        .await
        .assert_invalid_messages(&[("email", "This reset link no longer works. Ask for a new one.")]);

    assert_logs_in(&app, &user, "old-password").await;

    Ok(())
}

#[laravel::test]
async fn a_reset_link_opened_while_signed_in_waits_until_you_sign_out(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let user = create!(User::factory().member() { password: "old-password" }).await?;
    let path = link_from_team_page(&app, &admin, &user).await?;

    app.get(&path)
        .acting_as(&user)
        .await
        .assert_redirect_contains("/password");
    app.get(&path)
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("Password/Edit")
        .flash("toast", "You're already signed in. Change your password here.");

    // Signed in, the form isn't for you, and the link stays unused.
    app.post(&path)
        .acting_as(&user)
        .form([
            ("password", "new-password-1"),
            ("password_confirmation", "new-password-1"),
        ])
        .await
        .assert_redirect();
    assert_logs_in(&app, &user, "old-password").await;

    app.delete("/logout").acting_as(&user).await.assert_redirect();

    app.get(&path)
        .await
        .assert_inertia()
        .component("auth/ResetPassword")
        .equals("email", user.email.as_str());
    reset(&app, &path, "new-password-1")
        .await
        .assert_redirect_contains("/sources")
        .assert_authenticated_as(&user);
    assert_logs_in(&app, &user, "new-password-1").await;
    assert_cant_log_in(&app, &user, "old-password").await;

    Ok(())
}

#[laravel::test]
async fn an_admin_makes_a_reset_link_for_a_teammate(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = User::factory().create().await?;
    let member = create!(User::factory() { role: Role::Member, password: "old-password" }).await?;

    let path = link_from_team_page(&app, &admin, &member).await?;
    mail.assert_nothing_sent();

    // A second click right away doesn't replace the link they were just sent.
    app.post(format!("/users/{}/password-resets", member.id))
        .acting_as(&admin)
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("reset_link")
        .flash(
            "toast",
            "A reset link was made for them less than a minute ago. Try again in a minute.",
        );

    reset(&app, &path, "new-password-1")
        .await
        .assert_redirect_contains("/sources")
        .assert_authenticated_as(&member);
    assert_logs_in(&app, &member, "new-password-1").await;

    Ok(())
}

#[laravel::test]
async fn members_cant_make_reset_links_and_admins_cant_make_their_own(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = create!(User::factory() { role: Role::Member }).await?;

    app.post(format!("/users/{}/password-resets", admin.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    app.post(format!("/users/{}/password-resets", admin.id))
        .acting_as(&admin)
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("reset_link")
        .flash("toast", "Change your own password from the Password page.");

    Ok(())
}

#[laravel::test(app = app_with_mail)]
async fn with_mail_an_admin_made_link_goes_to_their_inbox(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let admin = User::factory().create().await?;
    let member = create!(User::factory() { role: Role::Member }).await?;

    app.post(format!("/users/{}/password-resets", member.id))
        .acting_as(&admin)
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("reset_link")
        .flash("toast", format!("Reset link emailed to {}.", member.email));

    let sent = mail.sent::<Message>();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].has_to(&member.email));
    assert!(sent[0].text().unwrap_or_default().contains("/reset-password?token="));

    Ok(())
}

#[laravel::test]
async fn the_server_command_sets_a_password(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "kim@example.com", password: "old-password" }).await?;

    app.command("users:password KIM@example.com")
        .expects_password("New password for kim@example.com", "new-password-1")
        .expects_password("Type it again", "new-password-1")
        .await
        .assert_successful();

    assert_logs_in(&app, &user, "new-password-1").await;
    assert_cant_log_in(&app, &user, "old-password").await;

    app.command("users:password kim@example.com")
        .expects_password("New password for kim@example.com", "another-password")
        .expects_password("Type it again", "a-typo")
        .await
        .assert_exit_code(1);
    assert_logs_in(&app, &user, "new-password-1").await;

    app.command("users:password nobody@example.com")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("No one on the team signs in as nobody@example.com.");

    Ok(())
}

#[laravel::test]
async fn changing_a_password_cancels_any_reset_link(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = create!(User::factory() { role: Role::Member, password: "old-password" }).await?;

    let path = link_from_team_page(&app, &admin, &member).await?;
    app.put("/password")
        .acting_as(&member)
        .form([
            ("current_password", "old-password"),
            ("password", "new-password-1"),
            ("password_confirmation", "new-password-1"),
        ])
        .await
        .assert_redirect_contains("/password/edit");

    app.get(&path).await.assert_inertia().equals("email", Value::Null);
    reset(&app, &path, "attacker-password").await.assert_invalid(&["email"]);
    assert_logs_in(&app, &member, "new-password-1").await;

    Ok(())
}

#[laravel::test]
async fn the_server_command_cancels_any_reset_link(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let member = create!(User::factory() { email: "kim@example.com", role: Role::Member }).await?;

    let path = link_from_team_page(&app, &admin, &member).await?;
    app.command("users:password kim@example.com")
        .expects_password("New password for kim@example.com", "new-password-1")
        .expects_password("Type it again", "new-password-1")
        .await
        .assert_successful();

    app.get(&path).await.assert_inertia().equals("email", Value::Null);

    Ok(())
}
