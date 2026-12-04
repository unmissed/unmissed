use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::sources;
use crate::models::{Invite, User};

/// The invite's token rides in the query string, not the path, so it stays out of the access log
/// and traces, which record only the path.
#[laravel::query]
pub struct JoinToken {
    pub token: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct Join {
    #[validate(required, password, confirmed)]
    password: Password,
}

/// The link for an invite.
pub fn link(token: &str) -> laravel::Result<String> {
    Ok(format!("{}?token={token}", route!(create)?))
}

pub async fn create(Query(join): Query<JoinToken>) -> laravel::Result<Response> {
    let invite = Invite::find_by_token(join.token.as_deref().unwrap_or_default()).await?;
    let email = invite.map(|invite| invite.email);

    Ok(inertia::render("auth/Join", props! { email }).into_response())
}

/// Links sent before tokens moved to the query string.
pub async fn legacy(Params(token): Params<String>) -> laravel::Result<Redirect> {
    let token: String = token.chars().filter(char::is_ascii_alphanumeric).collect();

    Ok(Redirect::to(link(&token)?))
}

pub async fn store(
    auth: Auth<User>,
    Query(join): Query<JoinToken>,
    Valid(form): Valid<Join>,
) -> laravel::Result<Redirect> {
    enum Joined {
        Gone,
        AlreadyOnTeam,
        New(User),
    }

    let joined = db::transaction(async |_| {
        User::lock_team().await?;

        let Some(invite) = Invite::find_by_token(join.token.as_deref().unwrap_or_default()).await? else {
            return Ok(Joined::Gone);
        };

        if User::query().filter(User::email.eq(&invite.email)).exists().await? {
            invite.delete().await?;
            return Ok(Joined::AlreadyOnTeam);
        }

        let user = create!(User {
            name: invite.email.split('@').next().unwrap_or("Teammate"),
            email: &invite.email,
            password: &form.password,
        })
        .await?;
        invite.delete().await?;

        Ok(Joined::New(user))
    })
    .await?;

    let user = match joined {
        Joined::Gone => invalid!(password => "This invite link no longer works. Ask for a new one."),
        Joined::AlreadyOnTeam => invalid!(password => "You're already on the team. Sign in instead."),
        Joined::New(user) => user,
    };

    auth.login(&user).remember(true).await?;
    inertia::flash("toast", "Welcome to the team.")?;

    Ok(redirect!(sources::index))
}
