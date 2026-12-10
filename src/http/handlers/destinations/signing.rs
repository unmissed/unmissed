use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::destinations::{self, DestinationInput};
use crate::models::{Destination, TeamPolicy};

#[laravel::input]
#[validate(authorize(TeamPolicy::manage))]
pub struct SigningForm {
    #[validate(invalid = "Choose on or off.")]
    pub signing: bool,
    #[validate(invalid = "Choose on or off.")]
    pub allow_unchecked: bool,
}

/// Turns Unmissed's signature on or off for a destination, and whether it takes webhooks whose
/// signature wasn't checked.
pub async fn update(me: Actor, destination: Destination, Valid(form): Valid<SigningForm>) -> laravel::Result<Redirect> {
    let mut input = DestinationInput::from(&destination);
    input.signing = Some(form.signing);
    input.allow_unchecked = Some(form.allow_unchecked);
    let updated = destinations::update(&me, &destination, input, None).await?.destination;

    let toast = if updated.signing != destination.signing {
        if updated.signing {
            "Signing is on. Have your app check Unmissed's signature with the secret below."
        } else {
            "Signing is off. Your app gets the sender's own signature again."
        }
    } else if updated.allow_unchecked != destination.allow_unchecked {
        if updated.allow_unchecked {
            "Webhooks whose signature wasn't checked now go here too."
        } else {
            "Only webhooks whose signature was checked go here now."
        }
    } else {
        "Nothing changed."
    };
    inertia::flash("toast", toast)?;

    Ok(Redirect::back())
}
