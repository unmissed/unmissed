use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::oauth;
use crate::http::handlers::password;
use crate::models::OauthGrant;

pub async fn destroy(me: Actor, grant: OauthGrant) -> laravel::Result<Redirect> {
    oauth::revoke(&me, &grant).await?;

    inertia::flash(
        "toast",
        format!("Disconnected. {} can no longer reach Unmissed.", grant.client_name),
    )?;

    Ok(redirect!(password::edit))
}
