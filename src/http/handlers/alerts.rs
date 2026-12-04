use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

pub mod pings;

use crate::actions;
use crate::models::{Alert, AlertKind, TeamPolicy, User};

#[laravel::input(fills = Alert)]
#[validate(authorize(TeamPolicy::manage))]
pub struct AlertForm {
    pub kind: AlertKind,
    #[validate(required, max_length(2048))]
    pub target: String,
}

impl AlertForm {
    fn checked(mut self) -> laravel::Result<Self> {
        self.target = self.target.trim().to_owned();

        let valid = match self.kind {
            AlertKind::Email => self.target.contains('@') && !self.target.contains(char::is_whitespace),
            AlertKind::Webhook => self.target.starts_with("https://") || self.target.starts_with("http://"),
        };

        if !valid {
            match self.kind {
                AlertKind::Email => invalid!(target => "Enter an email address, like you@example.com."),
                AlertKind::Webhook => invalid!(target => "Enter a URL starting with https://."),
            }
        }

        Ok(self)
    }
}

/// Admins only, since a webhook alert's URL can be a secret.
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Page> {
    me.authorize(TeamPolicy::manage, ()).await?;

    let alerts = Alert::query().order_by(Alert::id).get().await?;
    let email_ready = actions::mailer::delivers();

    Ok(inertia::render("Alerts/Index", props! { alerts, email_ready }))
}

pub async fn store(Valid(form): Valid<AlertForm>) -> laravel::Result<Redirect> {
    let form = form.checked()?;

    create!(Alert { ..form }).await?;

    inertia::flash("toast", "Alert added. Send a test to check it arrives.")?;

    Ok(redirect!(index))
}

pub async fn destroy(Authenticated(me): Authenticated<User>, alert: Alert) -> laravel::Result<Redirect> {
    me.authorize(TeamPolicy::manage, ()).await?;

    alert.delete().await?;

    inertia::flash("toast", "Alert removed.")?;

    Ok(redirect!(index))
}
