use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia;
use laravel::mail::{self, Message};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions;
use crate::actions::audit::{self, Entry};
use crate::http::handlers::{joins, team};
use crate::models::{AuditAction, Invite, Role, TeamPolicy, User};

#[laravel::input]
#[validate(authorize(TeamPolicy::manage))]
pub struct InviteForm {
    #[transform(lowercase)]
    #[validate(
        required.message("Enter their email."),
        email.message("Enter an email address, like you@example.com."),
        max_length(255).message("Keep this under :max characters.")
    )]
    pub email: String,
    #[validate(invalid = "Choose admin, member or viewer.")]
    pub role: Option<Role>,
}

pub async fn store(
    Authenticated(me): Authenticated<User>,
    Valid(form): Valid<InviteForm>,
) -> laravel::Result<Redirect> {
    let token = Invite::new_token();

    // Under the team lock, so two invites to one address can't both survive with different roles,
    // and an admin demoted on the way can't hand out a link.
    let mut invite = db::transaction(async |_| {
        User::lock_team().await?;

        if !User::still_admin(me.id).await? {
            laravel::abort!(403, "{}", TeamPolicy::ADMINS_ONLY);
        }
        if User::query().filter(User::email.eq(&form.email)).exists().await? {
            invalid!(email => "They're already on the team.");
        }

        Invite::query().filter(Invite::email.eq(&form.email)).delete().await?;
        let invite = create!(Invite {
            email: &form.email,
            role: form.role.unwrap_or(Role::Member),
            token_hash: Invite::hash(&token),
            expires_at: laravel::now().timestamp().plus((Invite::DAYS * 24).hours()),
        })
        .await?;
        audit::record(
            Some(&me),
            Entry::new(AuditAction::InviteSent)
                .on(invite.id, &invite.email)
                .details(json!({ "role": invite.role })),
        )
        .await?;

        Ok(invite)
    })
    .await?;

    let link = joins::link(&token)?;
    let message = Message::new()
        .subject("You're invited to Unmissed")
        .text(format!(
            "You've been invited to help run Unmissed, where your team's webhooks are kept safe and replayed when apps go down.\n\nSet a password to join (the link works for {} days):\n\n{link}",
            Invite::DAYS
        ));

    // The log mailer would write a live join link to the logs, so without a provider the link is
    // only shown to copy.
    let toast = if !actions::mailer::delivers() {
        "Invite created. Send them the link."
    } else if let Err(error) = mail::to(form.email.as_str()).send(message).await {
        tracing::warn!(%error, "Invite email couldn't be sent");
        "The email didn't send. Send them the link instead."
    } else {
        // The link is only in their inbox, so joining through it proves they own the address.
        update!(invite {
            emailed_at: laravel::now()
        })
        .await?;
        inertia::flash("toast", format!("Invite emailed. Only {} can use it.", form.email))?;

        return Ok(redirect!(team::index));
    };

    inertia::flash("invite_link", link)?;
    inertia::flash("invite_email", &form.email)?;
    inertia::flash("toast", toast)?;

    Ok(redirect!(team::index))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, invite: Invite) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    db::transaction(async |_| {
        audit::record(
            Some(&me),
            Entry::new(AuditAction::InviteCancelled).on(invite.id, &invite.email),
        )
        .await?;

        invite.delete().await
    })
    .await?;

    inertia::flash("toast", "Invite cancelled. The link no longer works.")?;

    Ok(redirect!(team::index))
}
