use laravel::db;
use laravel::hash::{self, MAX_PASSWORD_BYTES, Password};
use serde_json::json;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::reset_links;
use crate::models::{ApiTokenId, AuditAction, OauthGrantId, User};

#[derive(db::FromRow)]
struct Revoked<Id> {
    id: Id,
    name: String,
}

/// The person signing in with this email and password. Stands in for `Auth::validate`, which saves a
/// rehashed password over whatever is stored by then: signing in with the old password while it was
/// being reset could put it back. Here the new hash only replaces the one that was checked.
pub async fn verify(email: &str, password: &Password) -> laravel::Result<Option<User>> {
    if password.as_str().len() > MAX_PASSWORD_BYTES {
        return Ok(None);
    }
    let Some(mut user) = User::query().filter(User::email.eq(email)).first().await? else {
        // As slow as a real check, so the wait doesn't say who has an account.
        hash::make(password).await?;
        return Ok(None);
    };

    let matches = hash::check(password, &user.password).await;
    if !hash::needs_rehash(&user.password) {
        return Ok(matches.then_some(user));
    }

    // Made for a wrong password too, for the same reason.
    let rehashed = hash::make(password).await?;
    if !matches {
        return Ok(None);
    }

    let now = laravel::now().timestamp();
    let stored = db::query!(
        "UPDATE users SET password = {rehashed}, updated_at = {now}
         WHERE id = {user.id} AND password = {user.password}"
    )
    .update()
    .await?;
    if stored == 0 {
        return Ok(None);
    }
    // The session is fingerprinted with the hash it's given, so it must be the one stored.
    user.password = rehashed;

    Ok(Some(user))
}

/// Call under [`User::lock_team`] before making a credential or changing the password: the person as
/// they are now. A request from a session signed in before their password changed is refused, so
/// it can't make a credential that outlives [`sign_out_everywhere`].
pub async fn current(actor: &Actor) -> laravel::Result<User> {
    let user = User::find_or_fail(actor.user.id).await?;
    if user.password != actor.user.password {
        return Err(laravel::abort_with(401, "Your password changed. Sign in again."));
    }

    Ok(user)
}

/// Call under [`User::lock_team`], in the same transaction as a password change. Whoever had the
/// old password could have made a CLI token or connected an app with it, so those stop working
/// along with any reset link.
pub async fn sign_out_everywhere(actor: Option<&Actor>, user: &User) -> laravel::Result<()> {
    reset_links::revoke(user.id).await?;

    // The rows deleted, so one revoked meanwhile isn't logged twice.
    let tokens = db::query!("DELETE FROM api_tokens WHERE user_id = {user.id} RETURNING id, name")
        .select_as::<Revoked<ApiTokenId>>()
        .await?;
    for token in tokens {
        audit::record(
            actor,
            Entry::new(AuditAction::TokenRevoked)
                .on(token.id, &token.name)
                .details(json!({ "owner": user.email, "reason": "password" })),
        )
        .await?;
    }

    let apps = db::query!("DELETE FROM oauth_grants WHERE user_id = {user.id} RETURNING id, client_name AS name")
        .select_as::<Revoked<OauthGrantId>>()
        .await?;
    for app in apps {
        audit::record(
            actor,
            Entry::new(AuditAction::AppDisconnected)
                .on(app.id, &app.name)
                .details(json!({ "owner": user.email, "reason": "password" })),
        )
        .await?;
    }

    Ok(())
}
