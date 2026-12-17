use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn guests_cannot_see_the_dashboard(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let source = app::models::Source::factory().create().await?;

    app.get("/sources").await.assert_redirect_contains("/login");
    app.get(format!("/sources/{}", source.id))
        .await
        .assert_redirect_contains("/login");
    app.get("/sources/create").await.assert_redirect_contains("/login");
    app.get("/").await.assert_redirect_contains("/login");

    app.get("/sources").acting_as(&user).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_fresh_install_asks_for_an_admin_account(app: Application) {
    app.get("/login").await.assert_redirect_contains("/setup");
    app.get("/setup").await.assert_ok().assert_inertia().component("Setup");
}

#[laravel::test]
async fn setup_creates_the_admin_and_logs_them_in(app: Application) -> laravel::Result<()> {
    let code = app::actions::setup::code()?;
    let response = app
        .post("/setup")
        .form([
            ("setup_code", code.as_str()),
            ("email", "Admin@Example.com"),
            ("password", "correct-horse"),
            ("password_confirmation", "correct-horse"),
        ])
        .await;

    response.assert_redirect_to("/").assert_authenticated();
    app.assert_database_has("users", json!({ "email": "admin@example.com", "role": "admin" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn setup_is_closed_once_an_admin_exists(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;

    let code = app::actions::setup::code()?;
    app.get("/setup").await.assert_redirect_contains("/login");

    app.post("/setup")
        .form([
            ("setup_code", code.as_str()),
            ("email", "intruder@example.com"),
            ("password", "correct-horse"),
            ("password_confirmation", "correct-horse"),
        ])
        .await
        .assert_redirect_contains("/login")
        .assert_guest();

    app.assert_database_count("users", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_admin_can_log_in_and_out(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "correct-horse" }).await?;

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "wrong")])
        .await
        .assert_guest();

    let response = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "correct-horse")])
        .await;
    response.assert_redirect_to("/").assert_authenticated_as(&user);

    app.delete("/logout")
        .with_cookies_from(&response)
        .await
        .assert_redirect_contains("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_remembered_login_outlasts_the_session(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "correct-horse" }).await?;

    let remembered = app
        .post("/login")
        .form([
            ("email", user.email.as_str()),
            ("password", "correct-horse"),
            ("remember", "true"),
        ])
        .await
        .cookie("remember_web")
        .expect("logging in with remember sets a remember cookie");

    app.get("/")
        .cookie("remember_web", &remembered)
        .await
        .assert_ok()
        .assert_authenticated_as(&user);

    // Cookies from before Laravel Rust 0.4 carry no expiry: they sign the person out, once, rather
    // than fail the request.
    let mut old = serde_json::from_str::<serde_json::Value>(&remembered)?;
    old.as_object_mut().and_then(|cookie| cookie.remove("expires"));
    app.get("/")
        .cookie("remember_web", old.to_string())
        .await
        .assert_redirect_contains("/login")
        .assert_cookie_expired("remember_web")
        .assert_guest();

    Ok(())
}
