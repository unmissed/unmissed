use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use serde_json::json;

use crate::models::{Invite, User};

pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Page> {
    let users: Vec<_> = User::query()
        .order_by(User::id)
        .get()
        .await?
        .into_iter()
        .map(|user| {
            json!({
                "id": user.id,
                "email": user.email,
                "role": user.role,
                "created_at": user.created_at,
                "you": user.id == me.id,
            })
        })
        .collect();
    let invites = Invite::query()
        .filter(Invite::expires_at.gt(laravel::now().timestamp()))
        .order_by(Invite::id)
        .get()
        .await?;

    Ok(inertia::render("Team/Index", props! { users, invites }))
}
