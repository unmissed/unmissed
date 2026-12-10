use app::models::{RatePer, Source, TeamPolicy, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

const ADMINS_ONLY: &str = "Only admins can do that. Ask an admin on your team.";

#[laravel::test]
async fn a_url_that_isnt_one_says_what_a_url_looks_like(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let message = "Enter a full URL, like https://your-app.com/webhooks.";

    app.post("/sources")
        .acting_as(&admin)
        .form([("name", "Stripe"), ("forward_url", "app.test/webhooks")])
        .await
        .assert_invalid_messages(&[("forward_url", message)]);

    app.post(format!("/sources/{}/destinations", source.id))
        .acting_as(&admin)
        .form([("_form", "new-destination"), ("url", "not a url")])
        .await
        .assert_invalid_in("new-destination", &["url"]);

    Ok(())
}

#[laravel::test]
async fn mismatched_passwords_are_flagged_under_confirm_password(app: Application) {
    app.post("/setup")
        .form([
            ("email", "admin@example.com"),
            ("password", "correct-horse"),
            ("password_confirmation", "correct-horsf"),
        ])
        .await
        .assert_invalid_messages(&[("password_confirmation", "The two passwords don't match.")])
        .assert_valid(&["password"]);

    for blank in ["", "   "] {
        app.post("/setup")
            .form([
                ("email", "admin@example.com"),
                ("password", "correct-horse"),
                ("password_confirmation", blank),
            ])
            .await
            .assert_invalid_messages(&[("password_confirmation", "Confirm your password.")]);
    }

    app.post("/setup")
        .form([("email", "admin@example.com"), ("password", "correct-horse")])
        .await
        .assert_invalid_messages(&[("password_confirmation", "Confirm your password.")]);

    app.post("/setup")
        .form([
            ("email", "not-an-email"),
            ("password", "short"),
            ("password_confirmation", "short"),
        ])
        .await
        .assert_invalid_messages(&[
            ("email", "Enter an email address, like you@example.com."),
            ("password", "Use at least 8 characters."),
        ]);

    app.post("/setup")
        .form([("email", ""), ("password", "")])
        .await
        .assert_invalid_messages(&[("email", "Enter your email."), ("password", "Enter a password.")]);
}

#[laravel::test]
async fn a_wrong_password_says_so_plainly(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "wrong")])
        .await
        .assert_invalid_messages(&[("email", "Wrong email or password.")])
        .assert_guest();

    app.put("/password")
        .acting_as(&user)
        .form([
            ("current_password", "wrong"),
            ("password", "new-password-1"),
            ("password_confirmation", "new-password-1"),
        ])
        .await
        .assert_invalid_messages(&[("current_password", "That's not your current password.")]);

    Ok(())
}

#[laravel::test]
async fn members_are_told_only_admins_can_do_that(app: Application) -> laravel::Result<()> {
    let member = User::factory().member().create().await?;

    app.get("/sources/create")
        .acting_as(&member)
        .await
        .assert_forbidden()
        .assert_inertia()
        .component("Error")
        .equals("error.message", ADMINS_ONLY);

    app.post("/sources")
        .acting_as(&member)
        .form([("name", "Stripe"), ("forward_url", "https://app.test/stripe")])
        .await
        .assert_forbidden()
        .assert_inertia()
        .equals("error.message", ADMINS_ONLY);

    Ok(())
}

#[laravel::test]
async fn a_missing_page_says_it_doesnt_exist(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/no-such-page")
        .acting_as(&user)
        .await
        .assert_not_found()
        .assert_inertia()
        .component("Error")
        .equals("error.message", "This page doesn't exist.");

    app.get("/sources/999999")
        .acting_as(&user)
        .await
        .assert_not_found()
        .assert_inertia()
        .equals("error.message", "This page doesn't exist.");

    app.get("/no-such-page")
        .acting_as(&user)
        .header("accept", "application/json")
        .await
        .assert_not_found()
        .assert_header_contains("content-type", "application/json")
        .assert_json_path("message", "Not Found");

    Ok(())
}

/// Laravel only checks the host in production, where tests can't refresh the database.
fn app_in_production() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_URL", "http://localhost:8080"),
            ("OTEL_SDK_DISABLED", "true"),
            ("SESSION_DRIVER", "memory"),
            ("UNMISSED_IN_DOCKER", "false"),
        ])
        .create()
}

#[laravel::test(app = app_in_production)]
async fn opening_unmissed_at_another_address_says_where_it_runs(app: Application) {
    app.get("/login")
        .header("host", "127.0.0.1:8080")
        .await
        .assert_status(400)
        .assert_see("Unmissed runs at http://localhost:8080. Open it there, or set APP_URL to this address. Already there? Have your proxy pass the Host header.")
        .assert_see_html(r#"<a href="http://localhost:8080" target="_top">"#)
        .assert_dont_see("Bad request");
}

#[laravel::test]
async fn an_expired_form_says_to_reload(app: Application) {
    app.post("/login")
        .header("sec-fetch-site", "cross-site")
        .header("origin", "https://elsewhere.test")
        .form([("email", "sam@example.com"), ("password", "password")])
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch")
        .assert_see("This page expired. Reload and try again.")
        .assert_dont_see(TeamPolicy::ADMINS_ONLY);

    app.post("/login")
        .header("x-inertia", "true")
        .header("sec-fetch-site", "cross-site")
        .header("origin", "https://elsewhere.test")
        .form([("email", "sam@example.com"), ("password", "password")])
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch")
        .assert_see("This page expired. Reload and try again.")
        // Inertia shows this page in a frame, and the app's own pages refuse to load in one.
        .assert_see_html(r#"<a href="/" target="_top">Back to Unmissed</a>"#);
}

#[laravel::test]
async fn a_form_sent_to_a_missing_page_says_it_doesnt_exist(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/no-such-page")
        .acting_as(&user)
        .await
        .assert_not_found()
        .assert_see("This page doesn't exist.");

    app.delete("/no-such-page")
        .acting_as(&user)
        .header("accept", "application/json")
        .await
        .assert_not_found()
        .assert_json_path("message", "Not Found");

    Ok(())
}

#[laravel::test]
async fn a_name_thats_too_long_says_the_limit(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/tokens")
        .acting_as(&user)
        .form([("name", "x".repeat(101).as_str())])
        .await
        .assert_invalid_messages(&[("name", "Keep this under 100 characters.")]);

    Ok(())
}

#[laravel::test]
async fn opening_a_receiving_url_in_a_browser_says_what_its_for(app: Application) -> laravel::Result<()> {
    let source = Source::factory().create().await?;

    app.get(format!("/in/{}", source.token))
        .await
        .assert_status(405)
        .assert_header_contains("allow", "POST")
        .assert_see("This URL receives webhooks. Send it a POST and it shows up in Unmissed.");

    app.get(format!("/in/{}", source.token))
        .header("accept", "application/json")
        .await
        .assert_status(405)
        .assert_header_contains("allow", "POST")
        .assert_json_path("message", "Method Not Allowed");

    Ok(())
}

#[laravel::test]
async fn a_rate_of_one_reads_as_one_webhook(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = Source::factory()
        .forwarding_to("https://app.test/webhooks")
        .create()
        .await?;
    let mut destination = source.destinations().await?.remove(0);
    update!(destination {
        rate_limit: Some(1),
        rate_limit_per: Some(RatePer::Second),
    })
    .await?;

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("destinations.0.rate", "Up to 1 webhook per second");

    update!(destination { rate_limit: Some(30) }).await?;

    app.get(format!("/sources/{}", source.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("destinations.0.rate", "Up to 30 webhooks per second");

    Ok(())
}

#[laravel::test]
async fn a_reset_link_opened_while_signed_in_goes_to_the_password_page(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "sam@example.com" }).await?;

    app.get("/reset-password?token=anything&email=sam@example.com")
        .acting_as(&user)
        .follow_redirects()
        .await
        .assert_inertia()
        .component("Password/Edit")
        .flash("toast", "You're already signed in. Change your password here.");

    app.get("/reset-password?token=anything&email=sam@example.com")
        .await
        .assert_inertia()
        .component("auth/ResetPassword");

    Ok(())
}
