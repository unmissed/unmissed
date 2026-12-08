use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::oauth::{self, Resource};
use crate::actions::passwords;
use crate::models::{AuditAction, User};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePassword {
    #[validate(
        required.message("Enter your current password."),
        current_password.message("That's not your current password.")
    )]
    current_password: Password,
    #[validate(
        required.message("Enter a new password."),
        password.message("Use at least :min characters.")
    )]
    password: Password,
    #[validate(
        required.message("Confirm your password."),
        same(password).message("The two passwords don't match.")
    )]
    password_confirmation: Password,
}

pub async fn edit(me: Actor) -> laravel::Result<Page> {
    let apps: Vec<_> = oauth::connected(&me)
        .await?
        .into_iter()
        .map(|app| {
            json!({
                "id": app.grant.id,
                "name": app.grant.client_name,
                "scope": app.grant.scope,
                "api": Resource::of(&app.grant).map(Resource::audit_name),
                "sends_back_to": app.grant.redirect_host,
                "computers": app.computers,
                "last_used_at": app.last_used_at,
                "created_at": app.grant.created_at,
            })
        })
        .collect();

    Ok(inertia::render("Password/Edit", props! { apps }))
}

pub async fn update(auth: Auth<User>, me: Actor, Valid(form): Valid<UpdatePassword>) -> laravel::Result<Redirect> {
    db::transaction(async |_| {
        User::lock_team().await?;
        passwords::current(&me).await?;
        passwords::sign_out_everywhere(Some(&me), &me).await?;
        auth.update_password(&form.password).await?;
        audit::record(Some(&me), Entry::new(AuditAction::PasswordChanged).on(me.id, &me.email)).await
    })
    .await?;

    inertia::flash(
        "toast",
        "Password changed. You're signed out everywhere else, including CLI tokens and connected apps.",
    )?;

    Ok(redirect!(edit))
}
