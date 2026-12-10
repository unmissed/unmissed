use laravel::inertia::{self, Page, props};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::search::{self, Filters};
use crate::actions::{alerts, destinations as destination_actions};
use crate::http::handlers::{destinations, sources};
use crate::models::DestinationId;

const RECENT_WEBHOOKS: i64 = 8;

/// A destination that's down, named by its host alone, since its full URL can carry a secret.
#[derive(Serialize)]
struct DownDestination {
    id: DestinationId,
    host: String,
    down_since: Timestamp,
    held: i64,
}

/// Where everyone lands: a guide to the first source and destination until a source sends
/// somewhere, then what's happening across every source.
#[laravel::auth::page(home)]
pub async fn index(me: Actor) -> laravel::Result<Page> {
    let sources = sources::summaries(&me).await?;
    let listed = destination_actions::list(&me)
        .await?
        .into_iter()
        .map(|details| details.destination)
        .collect();
    let down: Vec<DownDestination> = destinations::health(listed)
        .await?
        .into_iter()
        .filter_map(|health| {
            Some(DownDestination {
                id: health.destination.id,
                host: alerts::host(&health.destination.url),
                down_since: health.down_since?,
                held: health.waiting,
            })
        })
        .collect();
    let recent = search::list(&me, &Filters::default(), None, RECENT_WEBHOOKS)
        .await?
        .webhooks;

    Ok(inertia::render("Overview", props! { sources, down, recent }))
}
