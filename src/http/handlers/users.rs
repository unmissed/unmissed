use laravel::db;
use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

pub mod password_resets;

use crate::actions::actor::Actor;
use crate::actions::audit::{self, Entry};
use crate::actions::oauth;
use crate::http::handlers::team;
use crate::models::{ApiTokenId, AuditAction, Change, Role, TeamPolicy, User};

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

pub async fn update(me: Actor, user: User, Valid(form): Valid<RoleForm>) -> laravel::Result<Redirect> {
    if user.id == me.id {
        inertia::flash("toast", "You can't change your own role. Ask another admin to do it.")?;
        return Ok(redirect!(team::index));
    }

    let refusal = db::transaction(async |_| {
        User::lock_team().await?;
        // Read again under the lock, so the log has the role this changed from.
        let Some(mut user) = User::find(user.id).await? else {
            laravel::abort!(404);
        };

        let refusal = refusal(&me, &user).await?;
        if refusal.is_none() && user.role != form.role {
            let from = audit::role(user.role);
            update!(user { role: form.role }).await?;
            // Viewers can't use the CLI, so tokens they made as a member stop working for good. Their
            // apps keep reading, but lose full access for good too.
            if form.role == Role::Viewer {
                revoke_tokens(&me, &user).await?;
                oauth::limit_to_read(&me, &user).await?;
            }
            audit::record(
                Some(&me),
                Entry::new(AuditAction::RoleChanged)
                    .on(user.id, &user.email)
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

#[derive(db::FromRow)]
struct Revoked {
    id: ApiTokenId,
    name: String,
}

async fn revoke_tokens(me: &Actor, user: &User) -> laravel::Result<()> {
    // The rows deleted, so a token revoked meanwhile isn't logged twice.
    let tokens = db::query!("DELETE FROM api_tokens WHERE user_id = {user.id} RETURNING id, name")
        .select_as::<Revoked>()
        .await?;

    for token in tokens {
        audit::record(
            Some(me),
            Entry::new(AuditAction::TokenRevoked)
                .on(token.id, &token.name)
                .details(json!({ "owner": user.email })),
        )
        .await?;
    }

    Ok(())
}

pub async fn destroy(me: Actor, user: User) -> laravel::Result<Redirect> {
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
                Entry::new(AuditAction::MemberRemoved).on(user.id, &user.email),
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
