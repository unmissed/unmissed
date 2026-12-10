use app::models::{Invite, User};
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
use serde_json::json;

async fn invite(app: &Application, by: &User, email: &str) -> TestResponse {
    app.post("/invites").acting_as(by).form([("email", email)]).await
}

async fn token_for(app: &Application, by: &User, email: &str) -> laravel::Result<String> {
    let page = app
        .post("/invites")
        .acting_as(by)
        .form([("email", email)])
        .follow_redirects()
        .await
        .assert_inertia();
    let link = serde_json::to_value(page.page())?["flash"]["invite_link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    Ok(link.split("/join?token=").nth(1).unwrap_or_default().to_owned())
}

fn join(app: &Application, token: &str) -> TestRequest {
    app.post(format!("/join?token={token}")).form([
        ("password", "correct-horse-battery"),
        ("password_confirmation", "correct-horse-battery"),
    ])
}

#[laravel::test]
async fn an_admin_can_send_ten_invites_a_minute(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    app.freeze_time();
    let admin = User::factory().create().await?;

    for n in 0..10 {
        invite(&app, &admin, &format!("teammate{n}@example.com"))
            .await
            .assert_redirect_to("/team");
    }

    invite(&app, &admin, "one-too-many@example.com")
        .await
        .assert_status(429)
        .assert_header("retry-after", "6")
        .assert_inertia()
        .component("Error")
        .equals(
            "error",
            json!({ "status": 429, "message": "That's a lot of invites. Try again in 6 seconds." }),
        );
    app.assert_database_missing("invites", json!({ "email": "one-too-many@example.com" }))
        .await;

    app.travel(2.minutes());
    invite(&app, &admin, "one-too-many@example.com")
        .await
        .assert_redirect_to("/team");

    Ok(())
}

#[laravel::test]
async fn one_admins_limit_does_not_hold_back_another(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let busy = User::factory().create().await?;
    let other = User::factory().create().await?;

    for n in 0..10 {
        invite(&app, &busy, &format!("teammate{n}@example.com"))
            .await
            .assert_redirect_to("/team");
    }
    invite(&app, &busy, "kim@example.com").await.assert_status(429);

    invite(&app, &other, "kim@example.com")
        .await
        .assert_redirect_to("/team");

    Ok(())
}

#[laravel::test]
async fn opening_and_using_invite_links_is_limited_per_ip(app: Application) -> laravel::Result<()> {
    app.freeze_time();

    // Looking up a token and trying one count together...
    for _ in 0..5 {
        app.get("/join?token=guess").await.assert_ok();
        join(&app, "guess").await.assert_invalid(&["password"]);
    }

    app.get("/join?token=guess")
        .await
        .assert_status(429)
        .assert_header_present("retry-after")
        .assert_inertia()
        .component("Error")
        .equals(
            "error.message",
            "Too many tries. Wait 6 seconds and open your invite link again.",
        );
    join(&app, "guess").await.assert_status(429);

    app.get("/join?token=guess").with_ip([203, 0, 113, 7]).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_throttled_join_leaves_the_invite_usable(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let admin = User::factory().create().await?;
    let token = token_for(&app, &admin, "sam@example.com").await?;

    for _ in 0..10 {
        app.get(format!("/join?token={token}")).await.assert_ok();
    }
    join(&app, &token).await.assert_status(429).assert_guest();

    app.assert_database_count("invites", 1).await;
    app.assert_database_missing("users", json!({ "email": "sam@example.com" }))
        .await;
    assert!(Invite::find_by_token(&token).await?.is_some());

    app.travel(2.minutes());
    join(&app, &token).await.assert_redirect_to("/").assert_authenticated();
    app.assert_database_has("users", json!({ "email": "sam@example.com" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn a_throttled_guest_is_not_sent_to_the_sources_page(app: Application) -> laravel::Result<()> {
    for _ in 0..10 {
        app.get("/join").await.assert_ok();
    }

    // The error page links to sign in, not to sources, when no one is signed in.
    app.get("/join")
        .await
        .assert_status(429)
        .assert_inertia()
        .component("Error")
        .equals("auth.user", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn too_many_wrong_passwords_get_the_same_page(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "correct-horse" }).await?;

    for _ in 0..5 {
        app.post("/login")
            .form([("email", user.email.as_str()), ("password", "wrong")])
            .await
            .assert_guest();
    }

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "correct-horse")])
        .await
        .assert_status(429)
        .assert_guest()
        .assert_inertia()
        .component("Error")
        .satisfies("error.message", |message: String| {
            message.starts_with("Too many tries. Try again in ")
        });

    Ok(())
}

async fn log_in(app: &Application, email: &str, password: &str) -> TestResponse {
    app.post("/login")
        .form([("email", email), ("password", password)])
        .await
}

#[laravel::test]
async fn wrong_passwords_sent_at_once_still_stop_at_five(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "correct-horse" }).await?;
    let email = user.email.as_str();

    let tries = tokio::join!(
        log_in(&app, email, "wrong"),
        log_in(&app, email, "wrong"),
        log_in(&app, email, "wrong"),
        log_in(&app, email, "wrong"),
        log_in(&app, email, "wrong"),
        log_in(&app, email, "wrong"),
        log_in(&app, email, "wrong"),
        log_in(&app, email, "wrong"),
    );
    let tries = [tries.0, tries.1, tries.2, tries.3, tries.4, tries.5, tries.6, tries.7];
    let checked = tries
        .iter()
        .filter(|response| response.status().as_u16() != 429)
        .count();

    assert_eq!(checked, 5);

    Ok(())
}

#[laravel::test]
async fn signing_in_clears_the_wrong_passwords(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { password: "correct-horse" }).await?;
    let email = user.email.as_str();

    for _ in 0..4 {
        log_in(&app, email, "wrong").await.assert_invalid(&["email"]);
    }
    log_in(&app, email, "correct-horse")
        .await
        .assert_authenticated_as(&user);

    for _ in 0..5 {
        log_in(&app, email, "wrong").await.assert_invalid(&["email"]);
    }

    Ok(())
}

#[laravel::test]
async fn guessing_passwords_for_many_emails_is_limited_by_address(app: Application) -> laravel::Result<()> {
    for n in 0..10 {
        log_in(&app, &format!("guess{n}@example.com"), "wrong")
            .await
            .assert_invalid(&["email"]);
    }

    log_in(&app, "guess10@example.com", "wrong")
        .await
        .assert_status(429)
        .assert_header_present("retry-after");
    app.post("/login")
        .with_ip([203, 0, 113, 7])
        .form([("email", "guess10@example.com"), ("password", "wrong")])
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

#[laravel::test]
async fn an_admin_can_send_a_hundred_invites_a_day(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    app.freeze_time();
    let admin = User::factory().create().await?;

    for n in 0..100 {
        invite(&app, &admin, &format!("teammate{n}@example.com"))
            .await
            .assert_redirect_to("/team");
        app.travel(6.seconds());
    }

    // The wait is the day's, not the minute's, so trying again then works.
    let refused = invite(&app, &admin, "one-too-many@example.com").await;
    refused
        .assert_status(429)
        .assert_inertia()
        .satisfies("error", |error: serde_json::Value| {
            error["message"]
                .as_str()
                .is_some_and(|message| message.ends_with("minutes."))
        });
    let wait: u64 = refused.header("retry-after").unwrap().parse()?;
    assert!(wait > 60, "{wait}");

    app.travel((wait as i64).seconds());
    invite(&app, &admin, "one-too-many@example.com")
        .await
        .assert_redirect_to("/team");

    Ok(())
}
