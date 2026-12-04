use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia;
use laravel::prelude::*;

use crate::http::handlers::team;
use crate::models::User;

pub async fn destroy(Authenticated(me): Authenticated<User>, user: User) -> laravel::Result<Redirect> {
    if user.id == me.id {
        inertia::flash("toast", "You can't remove yourself. Ask a teammate to do it.")?;
        return Ok(redirect!(team::index));
    }

    let removed = db::transaction(async |_| {
        User::lock_team().await?;

        // A teammate may have removed you while this was on its way.
        if !User::query().filter(User::id.eq(me.id)).exists().await? {
            return Ok(false);
        }

        User::query().filter(User::id.eq(user.id)).delete().await?;

        Ok(true)
    })
    .await?;

    if !removed {
        laravel::abort!(403);
    }

    inertia::flash("toast", "Removed. They can no longer sign in.")?;

    Ok(redirect!(team::index))
}
