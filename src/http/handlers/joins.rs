use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::links;
use crate::http::handlers::sources;
use crate::models::{AuditAction, Invite, User};

/// The invite's token rides in the query string, not the path, so it stays out of the access log
/// and traces, which record only the path.
#[laravel::query]
pub struct JoinToken {
    pub token: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct Join {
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

pub fn link(token: &str) -> laravel::Result<String> {
    Ok(format!("{}?token={token}", links::on_app_url(&route!(create)?)))
}

pub async fn create(Query(join): Query<JoinToken>) -> laravel::Result<Response> {
    let invite = Invite::find_by_token(join.token.as_deref().unwrap_or_default()).await?;
    let role = invite.as_ref().map(|invite| invite.role);
    let email = invite.map(|invite| invite.email);

    Ok(inertia::render("auth/Join", props! { email, role }).into_response())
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

        // A teammate may cancel the invite while this is on its way; whoever deletes it first wins.
        if Invite::query().filter(Invite::id.eq(invite.id)).delete().await? == 0 {
            return Ok(Joined::Gone);
        }

        if User::query().filter(User::email.eq(&invite.email)).exists().await? {
            return Ok(Joined::AlreadyOnTeam);
        }

        let user = create!(User {
            name: invite.email.split('@').next().unwrap_or("Teammate"),
            email: &invite.email,
            password: &form.password,
            role: invite.role,
            email_verified_at: invite.emailed_at.map(|_| laravel::now().timestamp()),
        })
        .await?;
        audit::record(
            Some(&Actor::session(user.clone())),
            Entry::new(AuditAction::MemberJoined)
                .on(user.id as i64, &user.email)
                .details(json!({ "role": user.role })),
        )
        .await?;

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
