use laravel::auth::{Auth, Passwords};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::mail::{self, Message};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, invalid};
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::{self, links, passwords};
use crate::http::handlers::{overview, password};
use crate::models::{AuditAction, User};

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[transform(lowercase)]
    #[validate(
        required.message("Enter your email."),
        email.message("Enter an email address, like you@example.com.")
    )]
    email: String,
}

/// The token rides in the query string, not the path, so it stays out of the access log and
/// traces, which record only the path.
#[laravel::query]
pub struct ResetLink {
    #[default]
    token: String,
    #[default]
    email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct NewPassword {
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

/// A reset link for `email`, which must be the address the token was made for.
pub fn link(token: &str, email: &str) -> laravel::Result<String> {
    Ok(links::on_app_url(&route!(edit, token = token, email = email)?))
}

pub fn email(link: &str) -> Message {
    Message::new().subject("Reset your Unmissed password").text(format!(
        "Choose a new password for Unmissed here. The link works once, for an hour:\n\n{link}\n\nIf you didn't ask for this, ignore this email. Your password stays the same."
    ))
}

pub async fn create() -> Page {
    inertia::render("auth/ForgotPassword", props! { mail => actions::mailer::delivers() })
}

pub async fn store(passwords: Passwords<User>, Valid(form): Valid<ForgotPassword>) -> laravel::Result<Redirect> {
    // Without a provider the page explains who can help instead of showing the form.
    if !actions::mailer::delivers() {
        return Ok(redirect!(create));
    }

    // Sent in the background: waiting for the provider only when the address has an account would
    // say who has one.
    passwords
        .send_reset_link_with(&form.email, async |user, token| {
            mail::to(user.email.as_str()).send_background(email(&link(&token, &form.email)?))
        })
        .await?;

    Ok(redirect!(create).with("status", "If that email is on the team, a reset link is on its way."))
}

/// Signed in already, there's nothing to reset: the Password page changes it. The link is left
/// unused, so it still works after signing out.
pub async fn edit(
    passwords: Passwords<User>,
    auth: Auth<User>,
    Query(link): Query<ResetLink>,
) -> laravel::Result<Response> {
    if auth.check().await? {
        inertia::flash("toast", "You're already signed in. Change your password here.")?;
        return Ok(redirect!(password::edit).into_response());
    }

    let works = passwords.validate(&link.email, &link.token).await?.is_some();
    let email = works.then_some(link.email);

    Ok(inertia::render("auth/ResetPassword", props! { email }).into_response())
}

pub async fn update(
    passwords: Passwords<User>,
    auth: Auth<User>,
    Query(link): Query<ResetLink>,
    Valid(form): Valid<NewPassword>,
) -> laravel::Result<Redirect> {
    let user = db::transaction(async |_| {
        // Before the reset locks the user's row, the order role changes take.
        User::lock_team().await?;
        let user = match passwords.reset(&link.email, &link.token, &form.password).await {
            Err(error) if error.is::<InvalidInput>() => {
                invalid!(email => "This reset link no longer works. Ask for a new one.")
            }
            user => user?,
        };
        let actor = Actor::session(user.clone());
        passwords::sign_out_everywhere(Some(&actor), &user).await?;
        audit::record(
            Some(&actor),
            Entry::new(AuditAction::PasswordChanged)
                .on(user.id, &user.email)
                .details(json!({ "with": "reset_link" })),
        )
        .await?;

        Ok(user)
    })
    .await?;
    auth.login(&user).await?;
    inertia::flash(
        "toast",
        "Password changed. You're signed in here and signed out everywhere else.",
    )?;

    Ok(redirect!(overview::index))
}
