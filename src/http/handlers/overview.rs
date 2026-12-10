use laravel::inertia::{self, Page, props};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::actor::Actor;
use crate::actions::alerts;
use crate::actions::search::{self, Filters, WebhookRow};
use crate::http::handlers::{destinations, sources};
use crate::models::{Destination, DestinationId};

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

    // Lazy, so the guide's poll, which asks only for the sources, skips them.
    Ok(inertia::render(
        "Overview",
        props! {
            sources,
            down => inertia::lazy(async || down().await),
            recent => inertia::lazy(async move || recent(&me).await),
        },
    ))
}

async fn recent(me: &Actor) -> laravel::Result<Vec<WebhookRow>> {
    Ok(search::list(me, &Filters::default(), None, RECENT_WEBHOOKS)
        .await?
        .webhooks)
}

async fn down() -> laravel::Result<Vec<DownDestination>> {
    let down = Destination::query()
        .filter(Destination::alerted_at.is_not_null())
        .order_by(Destination::alerted_at)
        .get()
        .await?;

    Ok(destinations::health(down)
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
        .collect())
}
