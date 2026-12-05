use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::resends;
use crate::http::handlers::webhooks;
use crate::models::{TeamPolicy, Webhook};

#[laravel::input]
#[validate(authorize(TeamPolicy::resend))]
pub struct ResendForm {
    pub destination_id: Option<i64>,
}

pub async fn store(me: Actor, webhook: Webhook, Valid(form): Valid<ResendForm>) -> laravel::Result<Redirect> {
    if resends::one(&me, &webhook, form.destination_id).await?.is_none() {
        laravel::abort!(404);
    }

    inertia::flash("toast", "Resend queued.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
