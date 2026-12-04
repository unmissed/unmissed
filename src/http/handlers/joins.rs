use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::sources;
use crate::models::{Invite, User};

#[laravel::input]
#[validate(anyone)]
pub struct Join {
    #[validate(required, password, confirmed)]
    password: Password,
}

pub async fn create(Params(token): Params<String>) -> laravel::Result<Response> {
    let invite = Invite::find_by_token(&token).await?;
    let email = invite.map(|invite| invite.email);

    Ok(inertia::render("auth/Join", props! { email }).into_response())
}

pub async fn store(
    auth: Auth<User>,
    Params(token): Params<String>,
    Valid(form): Valid<Join>,
) -> laravel::Result<Redirect> {
    let Some(invite) = Invite::find_by_token(&token).await? else {
        invalid!(password => "This invite link no longer works. Ask for a new one.");
    };

    if User::query().filter(User::email.eq(&invite.email)).exists().await? {
        invite.delete().await?;
        invalid!(password => "You're already on the team. Sign in instead.");
    }

    let user = create!(User {
        name: invite.email.split('@').next().unwrap_or("Teammate"),
        email: &invite.email,
        password: &form.password,
    })
    .await?;
    invite.delete().await?;

    auth.login(&user).remember(true).await?;
    inertia::flash("toast", "Welcome to the team.")?;

    Ok(redirect!(sources::index))
}
