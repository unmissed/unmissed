use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;

use crate::http::handlers::{sessions, sources};
use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct NewAdmin {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, password, confirmed)]
    password: Password,
}

pub async fn create() -> laravel::Result<Response> {
    if User::query().exists().await? {
        return Ok(redirect!(sessions::create).into_response());
    }

    Ok(inertia::render("Setup", props! {}).into_response())
}

pub async fn store(auth: Auth<User>, Valid(form): Valid<NewAdmin>) -> laravel::Result<Redirect> {
    if User::query().exists().await? {
        return Ok(redirect!(sessions::create));
    }

    let user = create!(User {
        name: "Admin",
        email: &form.email,
        password: &form.password,
    })
    .await?;

    auth.login(&user).remember(true).await?;

    Ok(redirect!(sources::index))
}
