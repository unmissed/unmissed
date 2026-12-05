use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;

pub mod password_resets;

use crate::actions::audit::{self, Entry};
use crate::http::handlers::team;
use crate::models::{ApiToken, AuditAction, Change, Role, TeamPolicy, User};

#[laravel::input]
#[validate(authorize(TeamPolicy::manage))]
pub struct RoleForm {
    #[validate(invalid = "Choose admin, member or viewer.")]
    pub role: Role,
}

enum Refusal {
    NotAdmin,
    LastAdmin,
}

/// Call under `User::lock_team`, before demoting or removing `user`.
async fn refusal(me: &User, user: &User) -> laravel::Result<Option<Refusal>> {
    // A teammate may have removed or demoted you while this was on its way.
    if !User::still_admin(me.id).await? {
        return Ok(Some(Refusal::NotAdmin));
    }

    if !User::other_admins(user.id).await? {
        return Ok(Some(Refusal::LastAdmin));
    }

    Ok(None)
}

fn refused(refusal: Refusal) -> laravel::Result<Redirect> {
    match refusal {
        Refusal::NotAdmin => laravel::abort!(403, "{}", TeamPolicy::ADMINS_ONLY),
        Refusal::LastAdmin => inertia::flash("toast", "The team needs at least one admin.")?,
    }

    Ok(redirect!(team::index))
}

pub async fn update(
    Authenticated(me): Authenticated<User>,
    mut user: User,
    Valid(form): Valid<RoleForm>,
) -> laravel::Result<Redirect> {
    if user.id == me.id {
        inertia::flash("toast", "You can't change your own role. Ask another admin to do it.")?;
        return Ok(redirect!(team::index));
    }

    let refusal = db::transaction(async |_| {
        User::lock_team().await?;

        let refusal = refusal(&me, &user).await?;
        if refusal.is_none() && user.role != form.role {
            let from = audit::role(user.role);
            update!(user { role: form.role }).await?;
            // Viewers can't use the CLI, so tokens they made as a member stop working for good.
            if form.role == Role::Viewer {
                ApiToken::query().filter(ApiToken::user_id.eq(user.id)).delete().await?;
            }
            audit::record(
                Some(&me),
                Entry::new(AuditAction::RoleChanged)
                    .on(user.id as i64, &user.email)
                    .changes(vec![Change {
                        field: "role".to_owned(),
                        from: Some(from),
                        to: Some(audit::role(user.role)),
                        secret: false,
                    }]),
            )
            .await?;
        }

        Ok(refusal)
    })
    .await?;

    if let Some(refusal) = refusal {
        return refused(refusal);
    }

    inertia::flash("toast", format!("{} is now {}.", user.email, form.role.with_article()))?;

    Ok(redirect!(team::index))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, user: User) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    if user.id == me.id {
        inertia::flash("toast", "You can't remove yourself. Ask another admin to do it.")?;
        return Ok(redirect!(team::index));
    }

    let refusal = db::transaction(async |_| {
        User::lock_team().await?;

        let refusal = refusal(&me, &user).await?;
        if refusal.is_none() {
            User::query().filter(User::id.eq(user.id)).delete().await?;
            audit::record(
                Some(&me),
                Entry::new(AuditAction::MemberRemoved).on(user.id as i64, &user.email),
            )
            .await?;
        }

        Ok(refusal)
    })
    .await?;

    if let Some(refusal) = refusal {
        return refused(refusal);
    }

    inertia::flash("toast", "Removed. They can no longer sign in.")?;

    Ok(redirect!(team::index))
}
