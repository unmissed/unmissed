use laravel::auth::Passwords;
use laravel::db;
use laravel::inertia;
use laravel::mail;
use laravel::prelude::*;

use crate::actions;
use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::http::handlers::{password_resets, team};
use crate::models::{AuditAction, TeamPolicy, User};

pub async fn store(me: Actor, passwords: Passwords<User>, user: User) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    if user.id == me.id {
        inertia::flash("toast", "Change your own password from the Password page.")?;
        return Ok(redirect!(team::index));
    }

    // Under the team lock, so an admin demoted or removed on the way can't hand out a link, and
    // one made for a teammate removed meanwhile isn't left behind.
    let made = db::transaction(async |_| {
        User::lock_team().await?;

        if !User::still_admin(me.id).await? {
            laravel::abort!(403, "{}", TeamPolicy::ADMINS_ONLY);
        }
        if User::find(user.id).await?.is_none() {
            laravel::abort!(404);
        }

        let mut made = None;
        passwords
            .send_reset_link_with(&user.email, async |_, token| {
                made = Some(token);
                Ok(())
            })
            .await?;
        if made.is_some() {
            audit::record(
                Some(&me),
                Entry::new(AuditAction::ResetLinkMade).on(user.id, &user.email),
            )
            .await?;
        }

        Ok(made)
    })
    .await?;
    let Some(token) = made else {
        inertia::flash(
            "toast",
            "A reset link was made for them less than a minute ago. Try again in a minute.",
        )?;
        return Ok(redirect!(team::index));
    };
    let link = password_resets::link(&token, &user.email)?;

    // As with invites, the log mailer would write a live link to the logs, so without a provider
    // the link is only shown to copy.
    let toast = if !actions::mailer::delivers() {
        "Reset link made. Send it to them."
    } else if let Err(error) = mail::to(user.email.as_str()).send(password_resets::email(&link)).await {
        tracing::warn!(%error, "Password reset email couldn't be sent");
        "The email didn't send. Send them the link instead."
    } else {
        inertia::flash("toast", format!("Reset link emailed to {}.", user.email))?;
        return Ok(redirect!(team::index));
    };

    inertia::flash("reset_link", link)?;
    inertia::flash("reset_email", &user.email)?;
    inertia::flash("toast", toast)?;

    Ok(redirect!(team::index))
}
