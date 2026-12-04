use laravel::inertia;
use laravel::mail::{self, Message};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions;
use crate::http::handlers::{joins, team};
use crate::models::{Invite, Role, TeamPolicy, User};

#[laravel::input]
#[validate(authorize(TeamPolicy::manage))]
pub struct InviteForm {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    pub email: String,
    pub role: Option<Role>,
}

pub async fn store(Valid(form): Valid<InviteForm>) -> laravel::Result<Redirect> {
    if User::query().filter(User::email.eq(&form.email)).exists().await? {
        invalid!(email => "They're already on the team.");
    }

    Invite::query().filter(Invite::email.eq(&form.email)).delete().await?;

    let token = Invite::new_token();
    create!(Invite {
        email: &form.email,
        role: form.role.unwrap_or(Role::Member),
        token_hash: Invite::hash(&token),
        expires_at: laravel::now().timestamp().plus((Invite::DAYS * 24).hours()),
    })
    .await?;

    let link = joins::link(&token)?;
    let message = Message::new()
        .subject("You're invited to Unmissed")
        .text(format!(
            "You've been invited to help run Unmissed, where your team's webhooks are kept safe and replayed when apps go down.\n\nSet a password to join (the link works for {} days):\n\n{link}",
            Invite::DAYS
        ));
    // The log mailer would write a live join link to the logs, so the link is only shown to copy...
    if actions::mailer::delivers()
        && let Err(error) = mail::to(form.email.as_str()).send(message).await
    {
        tracing::warn!(%error, "Invite email couldn't be sent");
    }

    inertia::flash("invite_link", link)?;
    inertia::flash(
        "toast",
        if actions::mailer::delivers() {
            "Invite emailed. You can also send them the link."
        } else {
            "Invite created. Send them the link."
        },
    )?;

    Ok(redirect!(team::index))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, invite: Invite) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    invite.delete().await?;

    inertia::flash("toast", "Invite cancelled. The link no longer works.")?;

    Ok(redirect!(team::index))
}
