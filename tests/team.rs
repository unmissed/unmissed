use app::models::{Invite, Role, User};
use laravel::mail;
use laravel::testing::prelude::*;
use serde_json::json;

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

    // Without a mail provider the link is only shown to copy, never written to the log...
    mail.assert_nothing_sent();

    let link = serde_json::to_value(page.page())?["flash"]["invite_link"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(link.contains("/join?token="), "the team page shows the invite link");
    let token = link.split("/join?token=").nth(1).unwrap_or_default().to_owned();

    Ok(token)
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
        .assert_redirect_to("/sources")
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
        .assert_redirect_to("/sources");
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
    app.assert_database_has("users", json!({ "id": admin.id })).await;

    app.delete(format!("/users/{}", sam.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/team");
    app.assert_database_missing("users", json!({ "id": sam.id })).await;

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
    app.assert_database_has("users", json!({ "id": admin.id })).await;

    Ok(())
}
