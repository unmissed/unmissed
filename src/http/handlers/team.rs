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
                "verified": user.email_verified_at.is_some(),
                "created_at": user.created_at,
                "you": user.id == me.id,
            })
        })
        .collect();
    let invites: Vec<_> = Invite::query()
        .filter(Invite::expires_at.gt(laravel::now().timestamp()))
        .order_by(Invite::id)
        .get()
        .await?
        .into_iter()
        .map(|invite| {
            json!({
                "id": invite.id,
                "email": invite.email,
                "role": invite.role,
                "expires_at": invite.expires_at,
                "emailed": invite.emailed_at.is_some(),
            })
        })
        .collect();

    Ok(inertia::render("Team/Index", props! { users, invites }))
}
