use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::oauth;
use crate::http::handlers::password;
use crate::models::OauthGrant;

pub async fn destroy(me: Actor, grant: OauthGrant) -> laravel::Result<Redirect> {
    let computers = oauth::revoke(&me, &grant).await?;
    let disconnected = match computers {
        0 | 1 => "Disconnected.".to_owned(),
        computers => format!("Disconnected on {computers} computers."),
    };

    inertia::flash(
        "toast",
        format!("{disconnected} {} can no longer reach Unmissed.", grant.client_name),
    )?;

    Ok(redirect!(password::edit))
}
