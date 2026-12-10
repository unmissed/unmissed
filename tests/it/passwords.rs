use app::actions::oauth::{Resource, clients};
use app::models::{ApiToken, AuditAction, AuditEntry, OauthCode, OauthGrant, OauthToken, Role, Scope, TokenKind, User};
use laravel::mail::{self, Message};
use laravel::model::{create, update};
use laravel::str;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

// From RFC 7636, appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const CALLBACK: &str = "http://127.0.0.1:53682/callback";

/// Every way in besides a password: a CLI token, and an app on each API with its refresh token and
/// a code it hasn't traded in yet.
struct Credentials {
    cli: String,
    api: String,
    mcp: String,
    refreshes: Vec<String>,
    codes: Vec<String>,
}

async fn credentials_for(user: &User) -> laravel::Result<Credentials> {
    let cli = ApiToken::new_token();
    create!(ApiToken {
        user_id: user.id,
        name: "My laptop",
        token_hash: ApiToken::hash(&cli),
    })
    .await?;

    let mut tokens = Vec::new();
    let mut codes = Vec::new();
    for resource in [Resource::Api, Resource::Mcp] {
        let grant = create!(OauthGrant {
            user_id: user.id,
            client_id: clients::CLI,
            client_name: "Unmissed CLI",
            redirect_host: "localhost",
            scope: Scope::Write,
            resource: resource.uri(),
        })
        .await?;
        for kind in [TokenKind::Access, TokenKind::Refresh] {
            let token = OauthToken::new_token(kind);
            create!(OauthToken {
                grant_id: grant.id,
                kind: kind,
                token_hash: OauthToken::hash(&token),
                expires_at: laravel::now().timestamp().plus(1.hours()),
            })
            .await?;
            tokens.push(token);
        }
        let code = str::random(40);
        create!(OauthCode {
            grant_id: grant.id,
            code_hash: OauthToken::hash(&code),
            code_challenge: CHALLENGE,
            redirect_uri: CALLBACK,
            redirect_uri_sent: true,
            expires_at: laravel::now().timestamp().plus(10.minutes()),
        })
        .await?;
        codes.push(code);
    }
    let [api, api_refresh, mcp, mcp_refresh] = <[String; 4]>::try_from(tokens).expect("four tokens");

    Ok(Credentials {
        cli,
        api,
        mcp,
        refreshes: vec![api_refresh, mcp_refresh],
        codes,
    })
}

async fn mcp_status(app: &Application, token: &str) -> u16 {
    app.post("/mcp")
        .token(token)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#)
        .await
        .status()
        .as_u16()
}

async fn assert_credentials_work(app: &Application, credentials: &Credentials) {
    app.get("/api/v1/webhooks").token(&credentials.cli).await.assert_ok();
    app.get("/api/v1/webhooks").token(&credentials.api).await.assert_ok();
    assert_eq!(mcp_status(app, &credentials.mcp).await, 200);
}

async fn assert_credentials_stopped(app: &Application, credentials: &Credentials) {
    app.get("/api/v1/webhooks")
        .token(&credentials.cli)
        .await
        .assert_status(401);
    app.get("/api/v1/webhooks")
        .token(&credentials.api)
        .await
        .assert_status(401);
    assert_eq!(mcp_status(app, &credentials.mcp).await, 401);
    for refresh in &credentials.refreshes {
        app.post("/oauth/token")
            .form([
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh.as_str()),
                ("client_id", clients::CLI),
            ])
            .await
            .assert_status(400)
            .assert_json_path("error", "invalid_grant");
    }
    for code in &credentials.codes {
        app.post("/oauth/token")
            .form([
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", CALLBACK),
                ("client_id", clients::CLI),
                ("code_verifier", VERIFIER),
            ])
            .await
            .assert_status(400)
            .assert_json_path("error", "invalid_grant");
    }
}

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
        .assert_redirect_to("/")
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
        .assert_redirect_to("/")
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
        .assert_redirect_to("/")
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

#[laravel::test]
async fn an_admin_demoted_on_the_way_cant_make_a_reset_link(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let sam = User::factory().create().await?;
    let kim = create!(User::factory() { role: Role::Member }).await?;

    // Sam's request was already past the role check when Sam was demoted.
    let mut demoted = sam.clone();
    update!(demoted { role: Role::Member }).await?;

    app.post(format!("/users/{}/password-resets", kim.id))
        .acting_as(&sam)
        .await
        .assert_forbidden();
    app.assert_database_missing("audit_entries", serde_json::json!({ "action": "reset_link_made" }))
        .await;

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

#[laravel::test(app = app_with_mail)]
async fn a_reset_link_stops_cli_tokens_and_apps(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = create!(User::factory() { password: "old-password" }).await?;
    let teammate = User::factory().create().await?;
    let theirs = credentials_for(&user).await?;
    let others = credentials_for(&teammate).await?;
    assert_credentials_work(&app, &theirs).await;

    app.post("/forgot-password")
        .form([("email", user.email.as_str())])
        .await;
    let path = path_of(mail.sent::<Message>()[0].text().unwrap_or_default());
    reset(&app, &path, "new-password-1")
        .await
        .assert_authenticated_as(&user);

    assert_credentials_stopped(&app, &theirs).await;
    assert_credentials_work(&app, &others).await;
    let sentences: Vec<String> = AuditEntry::query()
        .filter(AuditEntry::action.is_in([AuditAction::TokenRevoked, AuditAction::AppDisconnected]))
        .order_by(AuditEntry::id)
        .get()
        .await?
        .iter()
        .map(AuditEntry::sentence)
        .collect();
    let email = &user.email;
    assert_eq!(
        sentences,
        [
            format!("{email} revoked {email}'s CLI token My laptop, since the password changed."),
            format!("{email} disconnected {email}'s app Unmissed CLI, since the password changed."),
            format!("{email} disconnected {email}'s app Unmissed CLI, since the password changed."),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn the_server_command_stops_cli_tokens_and_apps(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "kim@example.com" }).await?;
    let teammate = User::factory().create().await?;
    let theirs = credentials_for(&user).await?;
    let others = credentials_for(&teammate).await?;

    app.command("users:password kim@example.com")
        .expects_password("New password for kim@example.com", "new-password-1")
        .expects_password("Type it again", "new-password-1")
        .await
        .assert_successful()
        .assert_error_output_contains("including CLI tokens and connected apps");

    assert_credentials_stopped(&app, &theirs).await;
    assert_credentials_work(&app, &others).await;
    let revoked = AuditEntry::query()
        .filter(AuditEntry::action.eq(AuditAction::TokenRevoked))
        .first()
        .await?
        .expect("an entry");
    assert_eq!(
        revoked.sentence(),
        "A command on the server revoked kim@example.com's CLI token My laptop, since the password changed."
    );

    Ok(())
}

#[laravel::test]
async fn changing_your_password_stops_your_cli_tokens_and_apps(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "old-password" }).await?;
    let teammate = User::factory().create().await?;
    let theirs = credentials_for(&user).await?;
    let others = credentials_for(&teammate).await?;

    app.put("/password")
        .acting_as(&user)
        .form([
            ("current_password", "old-password"),
            ("password", "new-password-1"),
            ("password_confirmation", "new-password-1"),
        ])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            "Password changed. You're signed out everywhere else, including CLI tokens and connected apps.",
        )
        .has_count("apps", 0);

    assert_credentials_stopped(&app, &theirs).await;
    assert_credentials_work(&app, &others).await;

    Ok(())
}

#[laravel::test]
async fn a_session_from_before_a_password_change_cant_make_credentials(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "old-password" }).await?;
    let stale = user.clone();
    let mut changed = user.clone();
    update!(changed {
        password: "new-password-1"
    })
    .await?;

    app.post("/tokens")
        .acting_as(&stale)
        .form([("name", "My laptop")])
        .await
        .assert_status(401);

    let resource = Resource::Api.uri();
    let authorize = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("response_type", "code"),
            ("client_id", clients::CLI),
            ("redirect_uri", CALLBACK),
            ("code_challenge", CHALLENGE),
            ("code_challenge_method", "S256"),
            ("scope", "read write"),
            ("state", "xyz"),
            ("resource", resource.as_str()),
        ])
        .finish();
    app.post(format!("/oauth/authorize?{authorize}"))
        .acting_as(&stale)
        .form([("decision", "allow"), ("access", "write")])
        .await
        .assert_status(401);

    app.put("/password")
        .acting_as(&stale)
        .form([
            ("current_password", "old-password"),
            ("password", "attacker-password"),
            ("password_confirmation", "attacker-password"),
        ])
        .await
        .assert_status(401);

    app.assert_database_count("api_tokens", 0).await;
    app.assert_database_count("oauth_grants", 0).await;
    assert_logs_in(&app, &user, "new-password-1").await;

    Ok(())
}

#[laravel::test]
async fn signing_in_with_an_older_hash_rehashes_it(app: Application) -> laravel::Result<()> {
    // "password" at cost 5, while tests hash at 4.
    let older = "$2y$05$bIdkTsfRAgoLH2y9DiHFye88jp5PgtL4mA2IQECpjLf7wlDa.CjuS";
    assert!(laravel::hash::check("password", older).await);
    let user = User::factory().create().await?;
    laravel::db::query!("UPDATE users SET password = {older} WHERE id = {user.id}")
        .update()
        .await?;

    assert_cant_log_in(&app, &user, "wrong-password").await;
    let stored = User::find(user.id).await?.expect("the user").password;
    assert!(
        stored.as_str().starts_with("$2y$05$"),
        "a wrong password changes nothing"
    );

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_authenticated_as(&user);
    let stored = User::find(user.id).await?.expect("the user").password;
    assert!(
        stored.as_str().starts_with("$2y$04$"),
        "rehashed at the current cost: {}",
        stored.as_str()
    );
    assert!(laravel::hash::check("password", &stored).await);

    app.post("/login")
        .form([("email", "nobody@example.com"), ("password", "password")])
        .await
        .assert_invalid(&["email"]);

    Ok(())
}
