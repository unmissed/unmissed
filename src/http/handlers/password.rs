use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::audit::{self, Entry};
use crate::actions::reset_links;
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

pub async fn edit() -> Page {
    inertia::render("Password/Edit", props! {})
}

pub async fn update(
    auth: Auth<User>,
    Authenticated(me): Authenticated<User>,
    Valid(form): Valid<UpdatePassword>,
) -> laravel::Result<Redirect> {
    db::transaction(async |_| {
        auth.update_password(&form.password).await?;
        reset_links::revoke(me.id).await?;
        audit::record(
            Some(&me),
            Entry::new(AuditAction::PasswordChanged).on(me.id as i64, &me.email),
        )
        .await
    })
    .await?;

    inertia::flash(
        "toast",
        "Password changed. Anywhere else you were signed in, you're signed out.",
    )?;

    Ok(redirect!(edit))
}
