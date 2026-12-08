use laravel::db;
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

/// Call in the same transaction as a password change. Whoever had the old password could have made
/// a CLI token or connected an app with it, so those stop working along with any reset link.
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
