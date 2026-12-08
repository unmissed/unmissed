use laravel::console::{Console, command};
use laravel::db;
use laravel::model::update;

use crate::actions::audit::{self, Entry};
use crate::actions::passwords;
use crate::models::{AuditAction, User};

/// Set a teammate's password, such as when the only admin is locked out. Signs them out everywhere.
#[command("users:password")]
pub async fn users_password(
    /// The email they sign in with.
    email: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let email = email.trim().to_lowercase();
    let Some(mut user) = User::query().filter(User::email.eq(&email)).first().await? else {
        console.error(format!("No one on the team signs in as {email}."));
        return Ok(1);
    };

    let password = console
        .password(format!("New password for {email}"))
        .required(true)
        .validate(|password: &String| {
            if password.chars().count() >= 8 {
                Ok(())
            } else {
                Err("Use at least 8 characters.")
            }
        })
        .await?;
    let again = console.password("Type it again").required(true).await?;
    if again != password {
        console.error("Those didn't match. Nothing changed.");
        return Ok(1);
    }

    db::transaction(async |_| {
        User::lock_team().await?;
        passwords::sign_out_everywhere(None, &user).await?;
        update!(user { password: &password }).await?;
        audit::record(None, Entry::new(AuditAction::PasswordChanged).on(user.id, &user.email)).await
    })
    .await?;

    console.success(format!(
        "Password changed. {email} is signed out everywhere, including CLI tokens and connected apps, and can sign in with it now."
    ));

    Ok(0)
}
