use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;

use crate::http::handlers::team;
use crate::models::User;

pub async fn destroy(Authenticated(me): Authenticated<User>, user: User) -> laravel::Result<Redirect> {
    if user.id == me.id {
        inertia::flash("toast", "You can't remove yourself. Ask a teammate to do it.")?;
        return Ok(redirect!(team::index));
    }

    user.delete().await?;

    inertia::flash("toast", "Removed. They can no longer sign in.")?;

    Ok(redirect!(team::index))
}
