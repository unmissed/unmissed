use laravel::inertia;
use laravel::prelude::*;

use crate::actions::actor::Actor;
use crate::actions::oauth::{self, Resource};
use crate::http::handlers::password;
use crate::models::OauthGrantId;

/// Takes the grant's ID rather than the grant, since the newest sign-in that names an entry in
/// Connected apps may have ended since the page loaded.
pub async fn destroy(me: Actor, Params(id): Params<OauthGrantId>) -> laravel::Result<Redirect> {
    let message = match oauth::revoke(&me, id).await? {
        Some((grant, computers)) => {
            let disconnected = match computers {
                0 | 1 => "Disconnected.".to_owned(),
                computers => format!("Disconnected on {computers} computers."),
            };
            let api = match Resource::of(&grant) {
                Some(Resource::Mcp) => "the MCP server",
                _ => "the API",
            };

            format!("{disconnected} {} can no longer reach {api}.", grant.client_name)
        }
        None => "That sign-in already ended. If the app is still listed, disconnect it again.".to_owned(),
    };
    inertia::flash("toast", message)?;

    Ok(redirect!(password::edit))
}
