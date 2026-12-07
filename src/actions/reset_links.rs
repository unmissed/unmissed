use crate::models::UserId;

/// Cancels the user's password reset link, if they have one, so a link sent before a password
/// change can't undo it. The framework's broker has no call for this, so it forgets the cache
/// entry the broker keeps for each user.
pub async fn revoke(user_id: UserId) -> laravel::Result<()> {
    laravel::cache::forget(&format!("password_reset:web:{user_id}")).await?;

    Ok(())
}
