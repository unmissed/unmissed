use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::actor::Actor;
use crate::actions::resends;
use crate::http::handlers::webhooks;
use crate::models::{DestinationId, TeamPolicy, Webhook};

#[laravel::input]
#[validate(authorize(TeamPolicy::resend))]
pub struct ResendForm {
    pub destination_id: Option<String>,
}

pub async fn store(me: Actor, webhook: Webhook, Valid(form): Valid<ResendForm>) -> laravel::Result<Redirect> {
    let destination_id = match form
        .destination_id
        .as_deref()
        .map(str::parse::<DestinationId>)
        .transpose()
    {
        Ok(id) => id,
        Err(error) => invalid!(destination_id => error.to_string()),
    };
    if resends::one(&me, &webhook, destination_id).await?.is_none() {
        laravel::abort!(404);
    }

    inertia::flash("toast", "Resend queued.")?;

    Ok(redirect!(webhooks::show, &webhook))
}
