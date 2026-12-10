use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::passwords;
use crate::http::handlers::{overview, setup};
use crate::models::{AuditAction, User};

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(
        required.message("Enter your email."),
        email.message("Enter an email address, like you@example.com.")
    )]
    email: String,
    #[validate(required.message("Enter your password."))]
    password: Password,
    #[serde(default)]
    remember: bool,
}

#[laravel::auth::page(login)]
pub async fn create() -> laravel::Result<Response> {
    if !User::query().exists().await? {
        return Ok(redirect!(setup::create).into_response());
    }

    Ok(inertia::render("auth/Login", props! {}).into_response())
}

pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let limit = Limit::per_minute(5);
    let key = format!("login:{}|{}", login.email, login.request().ip());

    // Counted before checking, so a burst of parallel guesses can't all slip past the limit...
    rate_limit::attempt(&key, limit).await??;

    let Some(user) = passwords::verify(&login.email, &login.password).await? else {
        invalid!(email => "Wrong email or password.");
    };

    rate_limit::clear(&key).await?;
    auth.login(&user).remember(login.remember).await?;
    audit::record(Some(&Actor::session(user.clone())), Entry::new(AuditAction::SignedIn)).await?;

    Ok(Redirect::intended(overview::index, ()))
}

pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;

    inertia.clear_history();

    Ok(redirect!(create))
}
