use app::actions::setup;
use app::models::User;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

async fn submit(app: &Application, code: Option<&str>) -> TestResponse {
    let mut form = vec![
        ("email", "admin@example.com"),
        ("password", "correct-horse"),
        ("password_confirmation", "correct-horse"),
    ];
    form.extend(code.map(|code| ("setup_code", code)));

    app.post("/setup").form(form).await
}

#[laravel::test]
async fn setup_needs_the_code(app: Application) {
    submit(&app, None)
        .await
        .assert_invalid_messages(&[("setup_code", "Enter the setup code from the server log.")])
        .assert_guest();

    app.assert_database_count("users", 0).await;
}

#[laravel::test]
async fn a_wrong_code_creates_nobody(app: Application) {
    submit(&app, Some("ABCDE-FGHJK"))
        .await
        .assert_invalid_messages(&[("setup_code", "That code doesn't match. Copy it from the server log.")])
        .assert_guest();

    app.assert_database_count("users", 0).await;
}

#[laravel::test]
async fn the_code_works_however_it_was_typed(app: Application) -> laravel::Result<()> {
    let typed = format!(" {} ", setup::code()?.replace('-', "").to_lowercase());

    submit(&app, Some(&typed))
        .await
        .assert_redirect_contains("/sources")
        .assert_authenticated();
    app.assert_database_has("users", json!({ "email": "admin@example.com", "role": "admin" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_failed_form_does_not_keep_the_code_in_the_session(app: Application) -> laravel::Result<()> {
    let code = setup::code()?;

    app.post("/setup")
        .form([
            ("setup_code", code.as_str()),
            ("email", "admin@example.com"),
            ("password", "correct-horse"),
            ("password_confirmation", "correct-horsf"),
        ])
        .await
        .assert_invalid(&["password_confirmation"])
        .assert_session_has_input("email", "admin@example.com")
        .assert_session_missing_input("setup_code");

    Ok(())
}

#[laravel::test]
async fn the_code_stops_working_once_the_admin_exists(app: Application) -> laravel::Result<()> {
    let code = setup::code()?;
    submit(&app, Some(&code)).await.assert_authenticated();

    app.delete("/logout").await;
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
async fn guessing_the_code_is_rate_limited(app: Application) {
    for _ in 0..10 {
        submit(&app, Some("ABCDE-FGHJK")).await.assert_invalid(&["setup_code"]);
    }

    submit(&app, Some("ABCDE-FGHJK"))
        .await
        .assert_status(429)
        .assert_header_present("retry-after");
}

#[laravel::test]
async fn the_server_logs_the_code_only_until_setup_is_done(_app: Application) -> laravel::Result<()> {
    let announcement = setup::announcement().await?.expect("no account yet");
    assert!(announcement.contains(&setup::code()?), "{announcement}");

    User::factory().create().await?;

    assert_eq!(setup::announcement().await?, None);

    Ok(())
}

fn json_logs() -> Application {
    app::testing::configure().with_env("LOG_FORMAT", "json").create()
}

#[laravel::test(app = json_logs)]
async fn with_json_logs_the_code_is_a_json_line(_app: Application) -> laravel::Result<()> {
    let announcement = setup::announcement().await?.expect("no account yet");
    assert!(!announcement.contains('\n'), "{announcement}");

    let line: serde_json::Value = serde_json::from_str(&announcement)?;
    assert_eq!(line["level"], "info");
    let message = line["message"].as_str().unwrap_or_default();
    assert!(message.starts_with("Setup code: "), "{message}");
    assert!(message.contains(&setup::code()?), "{message}");

    Ok(())
}
