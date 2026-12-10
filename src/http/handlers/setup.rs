use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::setup;
use crate::http::handlers::{overview, sessions};
use crate::models::{AuditAction, Role, User};

#[laravel::input]
#[validate(anyone)]
pub struct NewAdmin {
    #[validate(required.message("Enter the setup code from the server log."))]
    setup_code: String,
    #[transform(lowercase)]
    #[validate(
        required.message("Enter your email."),
        email.message("Enter an email address, like you@example.com."),
        max_length(255).message("Keep this under :max characters.")
    )]
    email: String,
    #[validate(
        required.message("Enter a password."),
        password.message("Use at least :min characters.")
    )]
    password: Password,
    #[validate(
        required.message("Confirm your password."),
        same(password).message("The two passwords don't match.")
    )]
    password_confirmation: Password,
}

pub async fn create() -> laravel::Result<Response> {
    if User::query().exists().await? {
        return Ok(redirect!(sessions::create).into_response());
    }

    Ok(inertia::render("Setup", props! {}).into_response())
}

pub async fn store(auth: Auth<User>, Valid(form): Valid<NewAdmin>) -> laravel::Result<Redirect> {
    if !setup::matches(&form.setup_code)? {
        invalid!(setup_code => "That code doesn't match. Copy it from the server log.");
    }

    // Two people opening a fresh install at once must not both become its admin.
    let user = db::transaction(async |_| {
        User::lock_team().await?;
        if User::query().exists().await? {
            return Ok(None);
        }

        let user = create!(User {
            name: "Admin",
            email: &form.email,
            password: &form.password,
            role: Role::Admin,
        })
        .await?;
        audit::record(
            Some(&Actor::session(user.clone())),
            Entry::new(AuditAction::TeamCreated),
        )
        .await?;

        Ok(Some(user))
    })
    .await?;
    let Some(user) = user else {
        return Ok(redirect!(sessions::create));
    };

    auth.login(&user).remember(true).await?;

    Ok(redirect!(overview::index))
}
