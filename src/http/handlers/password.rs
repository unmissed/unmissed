use laravel::auth::{Auth, Authenticated};
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::reset_links;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePassword {
    #[validate(required, current_password)]
    current_password: Password,
    #[validate(required, password, confirmed)]
    password: Password,
}

pub async fn edit() -> Page {
    inertia::render("Password/Edit", props! {})
}

pub async fn update(
    auth: Auth<User>,
    Authenticated(me): Authenticated<User>,
    Valid(form): Valid<UpdatePassword>,
) -> laravel::Result<Redirect> {
    auth.update_password(&form.password).await?;
    reset_links::revoke(me.id).await?;

    inertia::flash(
        "toast",
        "Password changed. Anywhere else you were signed in, you're signed out.",
    )?;

    Ok(redirect!(edit))
}
